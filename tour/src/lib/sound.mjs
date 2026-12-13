// The tour's synthesizer: it plays a sound a drawing run sends (run-worker.js's
// "sounds" message) on any BaseAudioContext, so the page plays it on its
// AudioContext and a test renders it with an OfflineAudioContext. It holds
// no DOM.
//
// A sound is a list of voices, each
//
//   { start, length, source, hertz, slideTo, volume, gains }
//
// start and length in seconds on the sound's clock, which starts at the
// sound's beginning; source one of "sine", "square", "triangle", "saw" and
// "noise"; hertz the tone's frequency (absent for noise), which glides
// linearly to slideTo across the voice's length when slideTo is a number;
// volume its loudness; and gains its loudness curves, each a list of
// [seconds on the sound's clock, level] joined by straight lines, the first
// level holding before the first point and the last after the last. The
// voice's loudness is volume times every curve.
//
// A tone is an OscillatorNode and noise an AudioBufferSourceNode over one
// buffer of white noise per context. Each goes through a GainNode for its
// volume, one per curve, and one the stop fades, in series, to the
// destination.

// How long a stopped sound takes to fade out, in seconds, so it ends with
// no click.
export const FADE_SECONDS = 0.01;

// The length of the noise buffer, in seconds, which loops.
const NOISE_SECONDS = 1;

const WAVES = { sine: "sine", square: "square", triangle: "triangle", saw: "sawtooth" };

// The white noise buffer of each context.
const noiseBuffers = new WeakMap();

function noiseOf(context) {
  let buffer = noiseBuffers.get(context);
  if (buffer) return buffer;
  const length = Math.round(context.sampleRate * NOISE_SECONDS);
  buffer = context.createBuffer(1, length, context.sampleRate);
  const data = buffer.getChannelData(0);
  for (let i = 0; i < length; i++) data[i] = Math.random() * 2 - 1;
  noiseBuffers.set(context, buffer);
  return buffer;
}

// levelAt answers a curve's level at s seconds on the sound's clock. Of
// two points at one time, the later holds from that time on.
export function levelAt(curve, s) {
  if (!curve.length) return 1;
  let i = -1; // the last point at or before s
  while (i + 1 < curve.length && curve[i + 1][0] <= s) i++;
  if (i < 0) return curve[0][1];
  if (i === curve.length - 1) return curve[i][1];
  const [[t0, v0], [t1, v1]] = [curve[i], curve[i + 1]];
  return v0 + ((v1 - v0) * (s - t0)) / (t1 - t0);
}

// playSound schedules voices, a sound's, on context into destination: the
// sound's beginning stands at context time at, and it is heard from offset
// seconds into it. A start time in the past is put at the context's now,
// and the whole sound moves with it. A voice that ended before offset is
// skipped; one under way at offset starts there, its frequency and every
// curve at their values for that moment. It answers { end, stop(when) }:
// end is the context time its last voice ends, and stop fades every voice
// out over FADE_SECONDS from when, the context's now unless given.
export function playSound(context, destination, voices, at, offset = 0) {
  offset = Math.max(0, offset);
  const from = Math.max(at + offset, context.currentTime);
  // The context time of the sound's beginning, after the clamp.
  const zero = from - offset;
  const fade = context.createGain();
  fade.connect(destination);
  const sources = [];
  let end = from;
  for (const v of voices) {
    const finish = v.start + v.length;
    if (finish <= offset) continue;
    const first = Math.max(v.start, offset);
    const when = zero + first;
    const stopAt = zero + finish;
    let source;
    if (v.source === "noise") {
      source = context.createBufferSource();
      source.buffer = noiseOf(context);
      source.loop = true;
      source.start(when, Math.random() * NOISE_SECONDS);
    } else {
      source = context.createOscillator();
      source.type = WAVES[v.source] ?? "sine";
      const slides = typeof v.slideTo === "number";
      const hertz = slides && v.length > 0 ? v.hertz + ((v.slideTo - v.hertz) * (first - v.start)) / v.length : v.hertz;
      source.frequency.setValueAtTime(hertz, when);
      if (slides) source.frequency.linearRampToValueAtTime(v.slideTo, stopAt);
      source.start(when);
    }
    source.stop(stopAt);
    let node = source;
    const volume = context.createGain();
    volume.gain.value = v.volume ?? 1;
    node.connect(volume);
    node = volume;
    for (const curve of v.gains ?? []) {
      const g = context.createGain();
      g.gain.setValueAtTime(levelAt(curve, first), when);
      for (const [s, level] of curve) if (s > first) g.gain.linearRampToValueAtTime(level, zero + s);
      node.connect(g);
      node = g;
    }
    node.connect(fade);
    sources.push({ source, stopAt });
    end = Math.max(end, stopAt);
  }
  const handle = {
    end,
    stop(when = context.currentTime) {
      const gone = when + FADE_SECONDS;
      fade.gain.cancelScheduledValues(when);
      fade.gain.setValueAtTime(1, when);
      fade.gain.linearRampToValueAtTime(0, gone);
      for (const { source, stopAt } of sources) {
        try {
          source.stop(Math.min(stopAt, gone));
        } catch {
          // A source the context already let go of.
        }
      }
      handle.end = Math.min(handle.end, gone);
    },
  };
  return handle;
}
