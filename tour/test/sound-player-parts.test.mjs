// The sound player's pure parts (src/lib/sound-player.mjs), in Node: the
// time axis's labels, the readout's times, the notes' names and places on
// the notes row, the wave's columns, and the shell the build writes.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { toHtml } from "hast-util-to-html";
import { axisTicks, formatTime, noteLayout, noteName, peaks, playerShell } from "../src/lib/sound-player.mjs";

test("the time axis has 3 to 8 labels at a round step", () => {
  assert.deepEqual(axisTicks(0.2).map((t) => t.label), ["0", "50ms", "100ms", "150ms", "200ms"]);
  assert.deepEqual(axisTicks(0.3).map((t) => t.label), ["0", "50ms", "100ms", "150ms", "200ms", "250ms", "300ms"]);
  assert.deepEqual(axisTicks(3).map((t) => t.label), ["0", "0.5s", "1s", "1.5s", "2s", "2.5s", "3s"]);
  assert.deepEqual(axisTicks(6).map((t) => t.label), ["0", "1s", "2s", "3s", "4s", "5s", "6s"]);
  let checked = 0;
  for (let ms = 1; ms <= 60000; ms = Math.ceil(ms * 1.07)) {
    const ticks = axisTicks(ms / 1000);
    assert.ok(ticks.length >= 3 && ticks.length <= 8, `${ms} ms has ${ticks.length} labels`);
    assert.equal(ticks[0].at, 0);
    assert.ok(ticks.at(-1).at <= ms / 1000 + 1e-9, `${ms} ms: no label past the end`);
    checked++;
  }
  assert.ok(checked > 100, `checked ${checked} lengths`);
});

test("the readout writes seconds to two places", () => {
  assert.equal(formatTime(0.123), "0.12s");
  assert.equal(formatTime(0.2), "0.20s");
  assert.equal(formatTime(-0.01), "0.00s");
  assert.equal(formatTime(12.5), "12.50s");
});

test("a tone is named as std::pitch writes a note, and any other pitch by its hertz", () => {
  assert.equal(noteName(440), "A4");
  assert.equal(noteName(523.2511306011972), "C5");
  assert.equal(noteName(783.9908719634985), "G5");
  assert.equal(noteName(110), "A2");
  assert.equal(noteName(466.1637615180899), "A#4");
  assert.equal(noteName(261.6255653005986), "C4");
  assert.equal(noteName(100), "100hz");
  assert.equal(noteName(261.5), "261.5hz");
});

test("the notes row places each voice by its pitch", () => {
  const tone = (hertz, more = {}) => ({ start: 0, length: 0.1, source: "sine", hertz, slideTo: null, volume: 1, gains: [], ...more });
  // Two notes use the row's height: the higher at the top.
  const two = noteLayout([tone(523.2511306011972), tone(783.9908719634985, { start: 0.1 })]);
  assert.deepEqual(two.map((b) => [b.label, b.from, b.to, b.start]), [["C5", 1, 1, 0], ["G5", 0, 0, 0.1]]);
  // One pitch sits in the middle.
  assert.deepEqual(noteLayout([tone(440)]).map((b) => [b.from, b.to]), [[0.5, 0.5]]);
  // Notes a semitone apart are evenly spaced.
  const three = noteLayout([tone(440), tone(466.1637615180899), tone(493.8833012561241)]);
  assert.deepEqual(three.map((b) => +b.from.toFixed(9)), [1, 0.5, 0]);
  // A slide ends at its end pitch.
  assert.deepEqual(noteLayout([tone(440, { slideTo: 220 })]).map((b) => [b.from, b.to]), [[0, 1]]);
  // Noise lies at the bottom, under the tones, and is named noise.
  const mix = noteLayout([{ start: 0, length: 0.15, source: "noise", volume: 0.3, gains: [] }, tone(110, { source: "square", length: 0.3 })]);
  assert.deepEqual(mix.map((b) => [b.label, b.noise, b.from]), [["noise", true, 1], ["A2", false, 0.35]]);
  assert.deepEqual(noteLayout([{ start: 0, length: 0.15, source: "noise", volume: 1, gains: [] }]).map((b) => b.from), [0.5]);
});

test("the wave is the quietest and loudest sample under each column", () => {
  const samples = Float32Array.from([0, 1, -1, 0.5, 0.25, -0.25, 0, 0]);
  assert.deepEqual([...peaks(samples, 4)], [0, 1, -1, 0.5, -0.25, 0.25, 0, 0]);
  assert.deepEqual([...peaks(samples, 1)], [-1, 1]);
  // More columns than samples: each column takes the sample under it.
  assert.deepEqual([...peaks(Float32Array.from([1, -1]), 4)], [1, 1, 1, 1, -1, -1, -1, -1]);
});

test("the build's shell has the heading, the axis and the controls", () => {
  const html = toHtml(playerShell(0.2));
  assert.match(html, /^<div class="nomi-player"><div class="nomi-out-head" data-pagefind-ignore=""><span class="nomi-out-title">Sound<\/span>/);
  assert.match(html, /<canvas class="nomi-player-canvas" aria-hidden="true"><\/canvas>/);
  assert.deepEqual([...html.matchAll(/<span class="nomi-player-tick[^"]*" style="left:([\d.]+)%">([^<]*)<\/span>/g)].map((m) => [m[1], m[2]]), [["0", "0"], ["25", "50ms"], ["50", "100ms"], ["75", "150ms"], ["100", "200ms"]]);
  assert.match(html, /<span class="nomi-hold-button is-held">Play<\/span><span class="nomi-loop-button">Loop<\/span><span class="nomi-player-time">0\.00s \/ 0\.20s<\/span>/);
  assert.doesNotMatch(html, /<button|role="slider"/, "without the client nothing is a control");
  const live = toHtml(playerShell(0.2, true));
  assert.match(live, /role="slider" tabindex="0" aria-label="Position in the sound" aria-valuemin="0" aria-valuemax="0.2"/);
  assert.match(live, /<button type="button" class="nomi-hold-button is-held" aria-label="Play the sound">Play<\/button><button type="button" class="nomi-loop-button" aria-pressed="false"/);
});
