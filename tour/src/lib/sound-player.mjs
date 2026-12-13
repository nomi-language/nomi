// The sound player: what a ```nomi-run block shows in place of a picture
// when its program hands the page one sound (std::sound's play), under the
// heading "Sound". It holds the sound's notes, one bar per voice placed by
// its start, its length and its pitch, over the sound's waveform, its real
// samples rendered once offline through sound.mjs, the code that plays it;
// a time axis; and its controls: Play (Pause while it plays, "Starting…"
// while a changed program compiles), Loop, the time, and the page's Mute.
// The program draws nothing: the page draws the notes and the wave on one
// canvas, in the site's colors, and the rest is DOM.
//
// The pure parts are exported for tests: axisTicks, formatTime, noteName,
// noteLayout and peaks. playerShell is the player's markup as a hast tree,
// which rehype-shiki.mjs puts in a block's static view and soundPlayer
// builds its live player from, so the two take the same room. soundPlayer
// is the live one; tour-client.mjs gives it the page's audio, its Mute
// button, the one-thing-sounds-at-a-time claim pictures use, and the run
// that asks the program for its sound.
import { playSound } from "./sound.mjs";

export const SOUND_LABEL = "Sound";
export const LOOP_LABEL = "Loop";
const SLIDER_LABEL = "Position in the sound";
const PLAY_LABEL = "Play the sound";
const PAUSE_LABEL = "Pause the sound";
const STARTING_LABEL = "The program is starting";
const LOOP_TITLE = "Play the sound again and again";
// What a run that ends with no sound handed over says, in the player's
// heading.
export const NO_SOUND_NOTE = "This program played no sound.";

// How far after a press the sound begins, in seconds, so its first notes
// are scheduled before they sound.
const LEAD_SECONDS = 0.03;
// How long before a pass ends a looping player schedules the next one, in
// seconds: the next pass starts on the audio clock where this one ends.
const AHEAD_SECONDS = 0.25;
// The notes row's height on the canvas, in CSS pixels; the wave takes the
// rest. tour.css sizes the canvas.
const NOTES_HEIGHT = 56;
// The rate the wave is rendered at when the page has no AudioContext yet.
const RATE = 48000;

const NAMES = ["C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B"];

// noteName names a tone of hertz as std::pitch's Display does for a note,
// "A4" or "C#5", and any other pitch by its hertz, "100hz" or "261.5hz".
export function noteName(hertz) {
  const n = Math.round(12 * Math.log2(hertz / 440));
  if (Math.abs(440 * 2 ** (n / 12) - hertz) <= hertz * 1e-9) {
    const midi = n + 69;
    return NAMES[((midi % 12) + 12) % 12] + (Math.floor(midi / 12) - 1);
  }
  return `${+hertz.toFixed(2)}hz`;
}

// semitones is a pitch's place in semitones above A4.
const semitones = (hertz) => 12 * Math.log2(hertz / 440);

// noteLayout places a sound's voices on the notes row: one bar per voice,
// { start, length, from, to, label, noise }, start and length in seconds,
// from and to its height where it starts and where it ends, from 0 at the
// row's top to 1 at its bottom, evenly spaced in semitones across the
// pitches the sound uses, so the highest note is at the top and the lowest
// at the bottom (a sound of one pitch in the middle). A tone that slides
// ends at its end pitch. Noise has no pitch: it lies at the bottom, under
// the tones, which then leave the bottom quarter to it. label is a tone's
// note (noteName) or "noise".
export function noteLayout(voices) {
  const tones = voices.filter((v) => v.source !== "noise" && v.hertz > 0);
  const noisy = tones.length < voices.length;
  const pitches = tones.flatMap((v) => [semitones(v.hertz), ...(typeof v.slideTo === "number" && v.slideTo > 0 ? [semitones(v.slideTo)] : [])]);
  const high = Math.max(...pitches);
  const low = Math.min(...pitches);
  const bottom = noisy ? 0.7 : 1;
  const place = (hertz) => (high === low ? bottom / 2 : ((high - semitones(hertz)) / (high - low)) * bottom);
  return voices.map((v) => {
    if (v.source === "noise" || !(v.hertz > 0)) return { start: v.start, length: v.length, from: tones.length ? 1 : 0.5, to: tones.length ? 1 : 0.5, label: "noise", noise: true };
    const from = place(v.hertz);
    const to = typeof v.slideTo === "number" && v.slideTo > 0 ? place(v.slideTo) : from;
    return { start: v.start, length: v.length, from, to, label: noteName(v.hertz), noise: false };
  });
}

// axisTicks answers the time axis's labels for a sound of seconds: 3 to 8
// times at a round step (1, 2 or 5 times a power of ten), each { at, label },
// at in seconds and label "0", then in milliseconds for a sound shorter
// than a second ("50ms") and in seconds for any other ("1s", "1.5s").
export function axisTicks(seconds) {
  const length = seconds > 0 ? seconds : 1;
  let step = 1e-4;
  for (let k = -4; k < 6; k++) {
    for (const m of [1, 2, 5]) {
      const s = m * 10 ** k;
      if (Math.floor(length / s + 1e-9) + 1 <= 8) {
        step = s;
        k = 6;
        break;
      }
    }
  }
  const ticks = [];
  for (let i = 0; i * step <= length + 1e-9; i++) {
    const at = +(i * step).toPrecision(12);
    ticks.push({ at, label: at === 0 ? "0" : length < 1 ? `${+(at * 1000).toPrecision(12)}ms` : `${at}s` });
  }
  // A sound shorter than two steps of any round size still gets three
  // labels: its start, its middle and its end.
  if (ticks.length < 3) return [0, length / 2, length].map((at, i) => ({ at, label: i === 0 ? "0" : formatTime(at) }));
  return ticks;
}

// formatTime writes a time in seconds as the readout does: "0.12s".
export function formatTime(s) {
  return `${Math.max(0, s).toFixed(2)}s`;
}

// peaks answers the loudest and quietest sample under each of columns
// columns spread across samples, as [min0, max0, min1, max1, ...]: the
// usual waveform. A column narrower than a sample takes the sample under
// it.
export function peaks(samples, columns) {
  const out = new Float32Array(columns * 2);
  const n = samples.length;
  for (let c = 0; c < columns; c++) {
    const from = Math.floor((c * n) / columns);
    const to = Math.max(from + 1, Math.floor(((c + 1) * n) / columns));
    let min = Infinity;
    let max = -Infinity;
    for (let i = from; i < to && i < n; i++) {
      if (samples[i] < min) min = samples[i];
      if (samples[i] > max) max = samples[i];
    }
    out[2 * c] = min === Infinity ? 0 : min;
    out[2 * c + 1] = max === -Infinity ? 0 : max;
  }
  return out;
}

const element = (tagName, properties, children = []) => ({ type: "element", tagName, properties, children });
const text = (value) => ({ type: "text", value });

// axisNodes is the time axis's labels for seconds (axisTicks), each at its
// place along the axis; the first sits right of its time and the last left
// of it, so neither leaves the player.
function axisNodes(seconds) {
  const length = seconds > 0 ? seconds : 1;
  const ticks = axisTicks(seconds);
  return ticks.map(({ at, label }, i) =>
    element("span", { className: "nomi-player-tick" + (i === 0 ? " is-first" : i === ticks.length - 1 && at >= length - 1e-9 ? " is-last" : ""), style: `left:${+((at / length) * 100).toFixed(4)}%` }, [text(label)]),
  );
}

// playerShell is the player's markup for a sound of seconds, as a hast
// tree: its heading, "Sound", with the Mute button; the canvas the notes
// and the wave are drawn on, with the playhead over it; the notes' names
// for a screen reader, which the canvas cannot give; the time axis; and
// the controls, Play, Loop and the time. The static view's (live false)
// buttons are spans and its canvas no slider, since without the client
// they do nothing; the live player's are buttons and a slider.
export function playerShell(seconds, live = false) {
  const control = (className, label, more = {}) => element(live ? "button" : "span", { ...(live ? { type: "button" } : {}), className, ...more }, [text(label)]);
  return element("div", { className: "nomi-player", ...(live ? { role: "group", ariaLabel: SOUND_LABEL } : {}) }, [
    element("div", { className: "nomi-out-head", dataPagefindIgnore: "" }, [
      element("span", { className: "nomi-out-title" }, [text(SOUND_LABEL)]),
      element("span", { className: "nomi-out-note", hidden: true }),
      ...(live ? [] : [element("span", { className: "nomi-mute-button" }, [text("Mute")])]),
    ]),
    element(
      "div",
      {
        className: "nomi-player-view",
        ...(live
          ? { role: "slider", tabIndex: 0, ariaLabel: SLIDER_LABEL, ariaValuemin: "0", ariaValuemax: String(seconds), ariaValuenow: "0", ariaValuetext: `${formatTime(0)} of ${formatTime(seconds)}` }
          : {}),
      },
      [element("canvas", { className: "nomi-player-canvas", ariaHidden: "true" }), element("span", { className: "nomi-player-head", ariaHidden: "true", style: "left:0%" })],
    ),
    element("span", { className: "nomi-sr-only nomi-player-notes" }),
    element("div", { className: "nomi-player-axis", ariaHidden: "true", dataPagefindIgnore: "" }, axisNodes(seconds)),
    element("div", { className: "nomi-player-control", dataPagefindIgnore: "" }, [
      control("nomi-hold-button is-held", "Play", live ? { ariaLabel: PLAY_LABEL } : {}),
      control("nomi-loop-button", LOOP_LABEL, live ? { ariaPressed: "false", title: LOOP_TITLE } : {}),
      element("span", { className: "nomi-player-time" }, [text(`${formatTime(0)} / ${formatTime(seconds)}`)]),
    ]),
  ]);
}

// elementOf builds the DOM of a hast tree playerShell answers.
function elementOf(node) {
  if (node.type === "text") return document.createTextNode(node.value);
  const el = document.createElement(node.tagName);
  for (const [key, value] of Object.entries(node.properties ?? {})) {
    if (value === false || value == null) continue;
    const name = key === "className" ? "class" : key === "tabIndex" ? "tabindex" : key.replace(/[A-Z]/g, (c) => "-" + c.toLowerCase());
    el.setAttribute(name, value === true ? "" : String(value));
  }
  for (const child of node.children ?? []) el.append(elementOf(child));
  return el;
}

// soundPlayer builds the live player for a sound of seconds, the length its
// record names, and answers it with the calls a block makes on its
// picture (tour-client.mjs's drawingStage): el, control, still(), start(),
// stop(), edited(), ended(id, clean) and sound(id, voices, seconds), with
// shown and sounds answering nothing, since nothing draws. host is the
// page's side:
//
//   audio()       the page's { context, master }, or null
//   wake()        makes or wakes it, inside the press that plays
//   muteButton()  the page's Mute button
//   claim(p)      p is the one thing that sounds: anything else stops
//   release(p)    p sounds no more
//   staged()      the voices the build staged for the program as the block
//                 now reads, { voices, seconds } or a promise of them, or
//                 null for none or a changed program
//   launch()      runs the program in the worker and answers its run's ids
//
// Play plays the voices it has for the program as the block reads: the
// staged ones, or the last ones a run handed over, with no worker. With
// none, Play runs the program (launch) and reads "Starting…" until it hands
// over its sound (sound), which it then plays. A run that ends with none
// says so (NO_SOUND_NOTE). The sound plays on the page's AudioContext,
// scheduled with sound.mjs's playSound, and the playhead follows the
// context's time each frame. At its end it stops and goes back to the
// start, or with Loop on plays again from the start, the next pass
// scheduled on the audio clock before this one ends. Pause holds the
// place. A click or a drag on the canvas, and the arrow keys, Home and End
// on it, move the place; Space anywhere in the player plays and pauses.
export function soundPlayer(seconds, host) {
  const el = elementOf(playerShell(seconds, true));
  const head = el.querySelector(".nomi-out-head");
  const note = el.querySelector(".nomi-out-note");
  const view = el.querySelector(".nomi-player-view");
  const canvas = el.querySelector(".nomi-player-canvas");
  const line = el.querySelector(".nomi-player-head");
  const axis = el.querySelector(".nomi-player-axis");
  const playButton = el.querySelector(".nomi-hold-button");
  const loopButton = el.querySelector(".nomi-loop-button");
  const time = el.querySelector(".nomi-player-time");
  const control = el.querySelector(".nomi-player-control");
  const names = el.querySelector(".nomi-player-notes");
  head.append(host.muteButton());

  let sound = null; // { voices, seconds } the player shows, or null
  let fresh = false; // whether sound is the program's as the block reads
  let generation = 0; // moves at each edit, so an answer for the text before is dropped
  let layout = []; // noteLayout of sound
  let samples = null; // the wave's samples, once rendered
  let rendering = false;
  let near = false; // whether the player is near the window
  let at = 0; // the place held, in seconds
  let playing = null; // { zero, passes, queued, frame } while the sound plays
  let runId = null; // the run asked for the sound, until it ends
  let wanted = false; // whether that run's sound plays when it comes
  let looping = false;
  let dragging = null; // { resume } while the reader drags the place

  const length = () => (sound ? sound.seconds : seconds);

  // show draws the controls, the readout and the playhead at the place.
  const show = () => {
    const starting = runId !== null && wanted;
    playButton.textContent = starting ? "Starting…" : playing ? "Pause" : "Play";
    playButton.classList.toggle("is-held", !playing);
    playButton.classList.toggle("is-starting", starting);
    playButton.setAttribute("aria-label", starting ? STARTING_LABEL : playing ? PAUSE_LABEL : PLAY_LABEL);
    const total = length();
    time.textContent = `${formatTime(at)} / ${formatTime(total)}`;
    line.style.left = `${total > 0 ? Math.min(100, (at / total) * 100) : 0}%`;
    view.setAttribute("aria-valuemax", String(total));
    view.setAttribute("aria-valuenow", String(+at.toFixed(3)));
    view.setAttribute("aria-valuetext", `${formatTime(at)} of ${formatTime(total)}`);
  };
  const say = (text) => {
    note.textContent = text;
    note.hidden = !text;
  };

  // draw paints the notes row and, once rendered, the wave, at the
  // canvas's size in device pixels, in the colors tour.css gives the
  // canvas: its color for the notes and the wave, its outline color for
  // noise and muted lines, and its text-decoration color for the notes'
  // names.
  const draw = () => {
    const dpr = globalThis.devicePixelRatio || 1;
    const w = Math.max(1, Math.round(canvas.clientWidth * dpr));
    const h = Math.max(1, Math.round(canvas.clientHeight * dpr));
    if (canvas.width !== w) canvas.width = w;
    if (canvas.height !== h) canvas.height = h;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const style = getComputedStyle(canvas);
    const ink = style.color;
    const muted = style.outlineColor;
    const words = style.textDecorationColor;
    ctx.clearRect(0, 0, w, h);
    const waves = !el.classList.contains("is-notes-only");
    const notesH = waves ? Math.min(h, Math.round(NOTES_HEIGHT * dpr)) : h;
    const total = length();
    const x = (s) => (total > 0 ? (s / total) * w : 0);
    // The notes: each bar as thick as the row's spacing allows, its name
    // on it where it fits.
    const thick = Math.max(4 * dpr, Math.min(14 * dpr, notesH / 5));
    const pad = thick / 2 + 3 * dpr;
    const y = (pos) => pad + pos * (notesH - 2 * pad);
    ctx.font = `${10 * dpr}px ${style.fontFamily}`;
    ctx.textBaseline = "middle";
    for (const bar of layout) {
      const x0 = x(bar.start);
      const x1 = Math.max(x0 + 2 * dpr, x(bar.start + bar.length));
      const [y0, y1] = [y(bar.from), y(bar.to)];
      ctx.beginPath();
      ctx.moveTo(x0, y0 - thick / 2);
      ctx.lineTo(x1, y1 - thick / 2);
      ctx.lineTo(x1, y1 + thick / 2);
      ctx.lineTo(x0, y0 + thick / 2);
      ctx.closePath();
      const color = bar.noise ? muted : ink;
      ctx.globalAlpha = 0.25;
      ctx.fillStyle = color;
      ctx.fill();
      ctx.globalAlpha = 1;
      ctx.strokeStyle = color;
      ctx.lineWidth = dpr;
      ctx.stroke();
      if (ctx.measureText(bar.label).width + 8 * dpr <= x1 - x0) {
        ctx.fillStyle = bar.noise ? muted : words;
        ctx.fillText(bar.label, x0 + 4 * dpr, y0);
      }
    }
    if (!waves) return;
    // The line between the rows, the wave's middle, and the wave: a line
    // from the quietest sample to the loudest under each column of pixels,
    // full scale at the row's edges, or the loudest sample's when a mix is
    // louder.
    ctx.fillStyle = muted;
    ctx.globalAlpha = 0.5;
    ctx.fillRect(0, notesH, w, Math.max(1, Math.round(dpr / 2)));
    const top = notesH + 4 * dpr;
    const half = (h - top - 4 * dpr) / 2;
    const mid = top + half;
    ctx.globalAlpha = 0.35;
    ctx.fillRect(0, Math.round(mid), w, Math.max(1, Math.round(dpr / 2)));
    ctx.globalAlpha = 1;
    if (!samples) return;
    const columns = peaks(samples, w);
    let scale = 1;
    for (const v of columns) scale = Math.max(scale, Math.abs(v));
    ctx.fillStyle = ink;
    for (let c = 0; c < w; c++) {
      const hi = mid - (columns[2 * c + 1] / scale) * half;
      const lo = mid - (columns[2 * c] / scale) * half;
      ctx.fillRect(c, hi, 1, Math.max(1, lo - hi));
    }
  };

  // render renders the sound's samples once, offline, as playSound plays
  // them, when the player is near the window, and draws them. A browser
  // with no OfflineAudioContext, or one that refuses it, shows the notes
  // alone.
  const render = () => {
    if (!sound || samples || rendering || !near) return;
    const Offline = globalThis.OfflineAudioContext ?? globalThis.webkitOfflineAudioContext;
    if (typeof Offline !== "function") {
      el.classList.add("is-notes-only");
      draw();
      return;
    }
    const mine = sound;
    rendering = true;
    try {
      const rate = host.audio()?.context.sampleRate ?? RATE;
      const context = new Offline(1, Math.max(1, Math.ceil(mine.seconds * rate)), rate);
      playSound(context, context.destination, mine.voices, 0);
      context.startRendering().then(
        (buffer) => {
          rendering = false;
          if (sound !== mine) return render();
          samples = buffer.getChannelData(0);
          draw();
        },
        () => {
          rendering = false;
          el.classList.add("is-notes-only");
          draw();
        },
      );
    } catch {
      rendering = false;
      el.classList.add("is-notes-only");
      draw();
    }
  };

  // use takes { voices, seconds } as the sound the player shows, fresh
  // when it is the program's as the block reads.
  const use = (played, isFresh) => {
    const changed = !sound || sound.seconds !== played.seconds;
    sound = { voices: played.voices ?? [], seconds: played.seconds };
    fresh = isFresh;
    layout = noteLayout(sound.voices);
    names.textContent = layout.length ? `Notes: ${layout.map((bar) => bar.label).join(", ")}.` : "";
    samples = null;
    if (changed) {
      axis.replaceChildren(...axisNodes(sound.seconds).map(elementOf));
      if (at > sound.seconds) at = 0;
    }
    playButton.classList.remove("is-stale");
    draw();
    render();
    show();
  };

  // halt stops the passes that play, holding the place they reached.
  const halt = () => {
    if (!playing) return;
    cancelAnimationFrame(playing.frame);
    for (const pass of playing.passes) pass.stop();
    playing = null;
  };
  // begin plays the sound from from seconds into it.
  const begin = (from) => {
    const a = host.audio();
    if (!a || !sound) return;
    halt();
    const zero = a.context.currentTime + LEAD_SECONDS - from;
    playing = { zero, passes: [playSound(a.context, a.master, sound.voices, zero, from)], queued: false, frame: 0 };
    playing.frame = requestAnimationFrame(follow);
  };
  // follow moves the playhead to the context's time, schedules the next
  // pass of a looping sound before this one ends, and at the end stops and
  // goes back to the start, or goes on into the next pass.
  const follow = () => {
    const a = host.audio();
    if (!playing || !a) return;
    const total = length();
    let s = a.context.currentTime - playing.zero;
    if (looping && total > 0 && !playing.queued && s >= total - AHEAD_SECONDS) {
      playing.passes.push(playSound(a.context, a.master, sound.voices, playing.zero + total, 0));
      playing.queued = true;
    }
    if (s >= total) {
      if (playing.queued) {
        playing.zero += total;
        playing.passes.shift();
        playing.queued = false;
        s -= total;
      } else {
        halt();
        at = 0;
        host.release(player);
        show();
        return;
      }
    }
    at = Math.max(0, s);
    show();
    playing.frame = requestAnimationFrame(follow);
  };

  // seekTo moves the place to s seconds; a sound that plays goes on from
  // there.
  const seekTo = (s) => {
    at = Math.min(Math.max(0, s), length());
    if (playing) begin(at);
    show();
  };
  const placeOf = (e) => {
    const box = canvas.getBoundingClientRect();
    return box.width > 0 ? ((e.clientX - box.left) / box.width) * length() : 0;
  };
  view.addEventListener("pointerdown", (e) => {
    if (e.button !== 0) return;
    view.focus({ preventScroll: true });
    try {
      view.setPointerCapture(e.pointerId);
    } catch {
      // A pointer the browser no longer has.
    }
    dragging = { resume: !!playing };
    halt();
    seekTo(placeOf(e));
  });
  view.addEventListener("pointermove", (e) => {
    if (dragging) seekTo(placeOf(e));
  });
  const letGo = () => {
    if (!dragging) return;
    const { resume } = dragging;
    dragging = null;
    if (resume) begin(at >= length() ? 0 : at);
    show();
  };
  view.addEventListener("pointerup", letGo);
  view.addEventListener("pointercancel", letGo);
  view.addEventListener("keydown", (e) => {
    const step = Math.max(0.01, length() / 20);
    const to = { ArrowLeft: at - step, ArrowDown: at - step, ArrowRight: at + step, ArrowUp: at + step, Home: 0, End: length() }[e.key];
    if (to === undefined) return;
    e.preventDefault();
    seekTo(to);
  });
  el.addEventListener("keydown", (e) => {
    if (e.key !== " " || e.target.closest("button")) return;
    e.preventDefault();
    toggle();
  });
  const toggle = () => {
    if (playing) {
      halt();
      host.release(player);
      show();
    } else player.start();
  };
  playButton.addEventListener("click", toggle);
  loopButton.addEventListener("click", () => {
    looping = !looping;
    loopButton.setAttribute("aria-pressed", String(looping));
    // A pass already scheduled after this one is let go when Loop goes off.
    if (!looping && playing?.queued) {
      playing.passes.pop().stop();
      playing.queued = false;
    }
  });

  // The canvas is drawn again when its size changes and when the site's
  // theme does, whose colors it reads.
  if (typeof ResizeObserver === "function") new ResizeObserver(() => draw()).observe(canvas);
  if (typeof MutationObserver === "function") {
    new MutationObserver(() => draw()).observe(document.documentElement, { attributes: true, attributeFilter: ["data-theme", "class"] });
  }
  globalThis.matchMedia?.("(prefers-color-scheme: dark)").addEventListener?.("change", () => draw());
  // The wave is rendered when the player nears the window.
  if (typeof IntersectionObserver === "function") {
    new IntersectionObserver((entries) => {
      near = entries.at(-1).isIntersecting;
      render();
    }, { rootMargin: "300px 0px" }).observe(el);
  } else near = true;

  // stagedSound takes the voices the build staged for the program as the
  // block reads, when there are any: answers whether there were.
  const stagedSound = (then = () => {}) => {
    const staged = host.staged();
    if (!staged) return false;
    const mine = generation;
    Promise.resolve(staged).then((played) => {
      if (mine !== generation) return;
      if (played) use(played, true);
      then(!!played);
    });
    return true;
  };
  // ask runs the program for its sound.
  const ask = () => {
    say("");
    wanted = true;
    runId = host.launch()[0] ?? null;
    show();
  };

  const player = {
    el,
    partner: null,
    // control is the element of the player's controls: a block names its
    // button Play (tour-client.mjs's runWord).
    get control() {
      return control;
    },
    running: () => runId,
    // still shows the staged voices, when the build staged any for the
    // program as the block reads.
    still() {
      if (!fresh) stagedSound();
      draw();
      show();
    },
    redraw() {},
    // start plays the sound the player has for the program as the block
    // reads, or asks the program for it.
    start() {
      if (playing || (runId !== null && wanted)) return;
      host.claim(player);
      host.wake();
      if (fresh && sound) {
        begin(at >= length() ? 0 : at);
        show();
        return;
      }
      if (stagedSound((found) => (found ? player.start() : ask()))) return;
      ask();
    },
    // stop stops the sound, holding its place, and a run asked for it
    // plays nothing when its sound comes.
    stop() {
      wanted = false;
      halt();
      host.release(player);
      show();
    },
    // edited stops the sound, whose program the reader changed: the next
    // Play asks the program again.
    edited() {
      generation++;
      player.stop();
      fresh = false;
      playButton.classList.add("is-stale");
    },
    shown: () => false,
    sounds() {},
    // sound hears that run id's program handed over its sound: the player
    // shows it and plays it from its start.
    sound(id, voices, secs) {
      if (id !== runId) return;
      use({ voices, seconds: secs }, true);
      if (!wanted) return;
      wanted = false;
      at = 0;
      begin(0);
      show();
    },
    // ended hears that run id ended, with no error when clean. A clean run
    // that handed over no sound says so.
    ended(id, clean = false) {
      if (id !== runId) return;
      const none = wanted;
      runId = null;
      wanted = false;
      if (none && clean) say(NO_SOUND_NOTE);
      if (!playing) host.release(player);
      show();
    },
  };
  show();
  return player;
}
