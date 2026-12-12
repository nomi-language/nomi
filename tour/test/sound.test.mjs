// The tour's synthesizer (src/lib/sound.mjs) plays a drawing run's sounds
// as the run describes them: each voice a tone of its wave, its frequency
// gliding to slideTo when it has one, or noise, as loud as its volume
// times its curves; begun at the context time given and heard from the
// offset given, a voice that ended before the offset skipped; and a stop
// fades every voice out within 10 ms.
//
// The first test reads levelAt in Node. The rest render sounds in headless
// Chrome with an OfflineAudioContext (chrome.mjs) and read the samples, so
// they say what a sound's samples are, not how it sounds; they skip
// without Chrome.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { levelAt } from "../src/lib/sound.mjs";
import { findChrome, openPage, serve } from "./chrome.mjs";

test("a curve's level is its points joined by straight lines", () => {
  const curve = [[0.1, 0], [0.2, 1], [0.5, 0.25]];
  assert.equal(levelAt(curve, 0), 0, "before the first point, the first point's level");
  assert.ok(Math.abs(levelAt(curve, 0.15) - 0.5) < 1e-12);
  assert.equal(levelAt(curve, 0.2), 1);
  assert.ok(Math.abs(levelAt(curve, 0.35) - 0.625) < 1e-12);
  assert.equal(levelAt(curve, 2), 0.25, "after the last point, the last point's level");
  assert.equal(levelAt([[0.1, 0], [0.1, 1]], 0.1), 1, "two points at one time step at it");
});

const PAGE = `<!doctype html><html><head><meta charset="utf-8"></head><body></body></html>`;

// IN_PAGE renders sounds offline: render(seconds, play) makes a mono
// OfflineAudioContext at RATE, calls play(context), and answers its
// samples; crossings counts a stretch's upward zero crossings, and peak and
// onset read its loudest sample and its first one that sounds.
const IN_PAGE = `
const { playSound } = await import("/nomi/sound.mjs");
const RATE = 48000;
const render = async (seconds, play) => {
  const context = new OfflineAudioContext(1, Math.round(seconds * RATE), RATE);
  await play(context);
  return (await context.startRendering()).getChannelData(0);
};
const part = (samples, from, to) => samples.subarray(Math.round(from * RATE), Math.round(to * RATE));
const crossings = (samples) => {
  let n = 0;
  for (let i = 1; i < samples.length; i++) if (samples[i - 1] < 0 && samples[i] >= 0) n++;
  return n;
};
const peak = (samples) => samples.reduce((m, x) => Math.max(m, Math.abs(x)), 0);
const onset = (samples, from = 0) => {
  for (let i = Math.round(from * RATE); i < samples.length; i++) if (Math.abs(samples[i]) > 1e-4) return i / RATE;
  return null;
};
const tone = (more) => ({ start: 0, length: 0.5, source: "sine", hertz: 440, slideTo: null, volume: 1, gains: [], ...more });
`;

test("the synthesizer renders a sound's voices as they say", async (t) => {
  const chrome = findChrome();
  if (!chrome) return t.skip("no Chrome; NOMI_CHROME names its binary");
  const server = await serve(PAGE);
  const profile = mkdtempSync(join(tmpdir(), "nomi-tour-chrome-"));
  let page = null;
  try {
    page = await openPage(chrome, `http://127.0.0.1:${server.address().port}/`, profile);
    const said = await page.evaluate(`(async () => {${IN_PAGE}
      const said = {};
      // A 440 Hz sine of half a second at volume 0.3.
      const sine = await render(0.6, (c) => playSound(c, c.destination, [tone({ volume: 0.3 })], 0));
      said.sine = { crossings: crossings(part(sine, 0, 0.6)), peak: peak(sine), after: peak(part(sine, 0.51, 0.6)) };
      // A curve that rises from 0 to 1 at 0.1 s and falls to 0 at 0.5 s.
      const swell = await render(0.5, (c) => playSound(c, c.destination, [tone({ gains: [[[0, 0], [0.1, 1], [0.5, 0]]] })], 0));
      let loudest = 0;
      for (let at = 0; at < 0.49; at += 0.01) if (peak(part(swell, at, at + 0.01)) > peak(part(swell, loudest, loudest + 0.01))) loudest = at;
      said.swell = { start: peak(part(swell, 0, 0.002)), loudest: loudest + 0.005, top: peak(swell) };
      // Two sounds whose beginnings stand 10 ticks apart.
      const pair = await render(0.5, (c) => {
        const short = [tone({ length: 0.05 })];
        playSound(c, c.destination, short, 0.05);
        playSound(c, c.destination, short, 0.05 + 10 / 60);
      });
      const first = onset(pair);
      said.apart = onset(pair, first + 0.1) - first;
      // A slide from 440 Hz to 880 Hz across half a second.
      const slide = await render(0.5, (c) => playSound(c, c.destination, [tone({ slideTo: 880 })], 0));
      said.slide = { first: crossings(part(slide, 0, 0.25)), second: crossings(part(slide, 0.25, 0.5)) };
      // A sound heard from past its one voice's end.
      const past = await render(0.3, (c) => playSound(c, c.destination, [tone({ length: 0.1 })], 0, 0.2));
      said.past = peak(past);
      // A sound that began 0.2 s ago, heard from 0.2 s into it, starts at
      // once, its voice under way: a tone of 0.5 s leaves 0.3 s.
      const late = await render(0.5, (c) => playSound(c, c.destination, [tone({})], -0.2, 0.2));
      said.late = { onset: onset(late) < 0.001, last: peak(part(late, 0.29, 0.3)) > 0.5, after: peak(part(late, 0.31, 0.5)) };
      // A second of tone stopped at 0.2 s.
      const stopped = await render(0.5, async (c) => {
        const sound = playSound(c, c.destination, [tone({ length: 1 })], 0);
        c.suspend(0.2).then(() => {
          sound.stop();
          c.resume();
        });
      });
      said.stopped = { before: peak(part(stopped, 0.1, 0.2)), after: peak(part(stopped, 0.2 + 0.01 + 1 / RATE, 0.5)) };
      return said;
    })()`);
    assert.ok(Math.abs(said.sine.crossings - 220) <= 1, `a 440 Hz sine of 0.5 s crosses zero upward about 220 times, not ${said.sine.crossings}`);
    assert.ok(Math.abs(said.sine.peak - 0.3) < 0.005, `its peak is its volume, 0.3, not ${said.sine.peak}`);
    assert.equal(said.sine.after, 0, "it is silent after its length");
    assert.ok(said.swell.start < 0.02, `a curve from 0 is silent at its start, not ${said.swell.start}`);
    assert.ok(Math.abs(said.swell.loudest - 0.1) <= 0.015, `it is loudest near 0.1 s, not ${said.swell.loudest}`);
    assert.ok(said.swell.top > 0.95, `and reaches 1 there, not ${said.swell.top}`);
    assert.ok(Math.abs(said.apart - 1 / 6) < 0.002, `sounds begun 10 ticks apart start 166.67 ms apart, not ${said.apart * 1000} ms`);
    assert.ok(said.slide.second > said.slide.first + 20, `a slide up crosses zero more in its second half: ${JSON.stringify(said.slide)}`);
    assert.equal(said.past, 0, "a sound heard from past its voices' end is silent");
    assert.deepEqual(said.late, { onset: true, last: true, after: 0 }, "a voice under way at the offset plays its rest at once");
    assert.ok(said.stopped.before > 0.9, `a stopped sound plays until its stop: ${said.stopped.before}`);
    assert.equal(said.stopped.after, 0, "and is silent from 10 ms after it");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
