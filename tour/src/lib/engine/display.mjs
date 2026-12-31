// The displays of a block's pictures, each a program that the module steps and
// a 2D context that it draws on: its input, its ticks and its frames
// (internal/stdcanvas/browser_js.go and clock_js.go, and cmd/nomi-draw, in Go).

import { frameOf, goalOf, InStep, judge, read, Sounds, TICKS, voicesOf } from "./frame.mjs";
import { Pads } from "./pads.mjs";

const EMOJI = '"Apple Color Emoji", "Segoe UI Emoji", "Noto Color Emoji"';
const FACES = {
  Sans: `system-ui, ${EMOJI}, sans-serif`,
  Serif: `ui-serif, Georgia, ${EMOJI}, serif`,
  Monospace: `ui-monospace, Menlo, Consolas, ${EMOJI}, monospace`,
};

const css = ({ red, green, blue }) => `rgb(${red}, ${green}, ${blue})`;

/** Where a stage is on a canvas: its scale and its center. */
function fit({ width, height }, stage) {
  const scale = stage.width > 0 && stage.height > 0 ? Math.min(width / stage.width, height / stage.height) : 0;
  return { scale, x: width / 2, y: height / 2 };
}

/** Draws a frame on a context, the whole of its canvas. */
export function draw(ctx, { stage, steps }) {
  const none = steps.findIndex((step) => !Object.hasOwn(STEPS, step.is));
  // The stage is the first line.
  if (none >= 0) throw new Error(`line ${none + 2}: "${steps[none].is}" is no step`);
  const { width, height } = ctx.canvas;
  const { scale, x, y } = fit(ctx.canvas, stage);
  ctx.save();
  ctx.setTransform(1, 0, 0, 1, 0, 0);
  ctx.clearRect(0, 0, width, height);
  if (scale <= 0) {
    ctx.restore();
    return;
  }
  ctx.setTransform(scale, 0, 0, -scale, x, y);
  ctx.beginPath();
  ctx.rect(-stage.width / 2, -stage.height / 2, stage.width, stage.height);
  ctx.clip();
  ctx.fillStyle = "rgb(255, 255, 255)";
  ctx.fillRect(-stage.width / 2, -stage.height / 2, stage.width, stage.height);
  let depth = 0;
  for (const step of steps) {
    if (step.is === "Save") depth++;
    if (step.is === "Restore" && depth-- === 0) depth = 0;
    else STEPS[step.is](ctx, step);
  }
  for (; depth >= 0; depth--) ctx.restore();
}

/** Draws an outline, by the method of the context that does. */
function stroke(ctx, { color, thickness }, method = "stroke", ...rest) {
  if (thickness <= 0) return;
  ctx.strokeStyle = css(color);
  ctx.lineWidth = thickness;
  ctx[method](...rest);
}

/** Draws the path that `path` makes, filled and outlined as the step says. */
function shape(ctx, { fill, outline }, path) {
  ctx.beginPath();
  path();
  if (fill) {
    ctx.fillStyle = css(fill);
    ctx.fill();
  }
  if (outline) stroke(ctx, outline);
}

const STEPS = {
  Save: (ctx) => ctx.save(),
  Restore: (ctx) => ctx.restore(),
  Move: (ctx, { x, y }) => ctx.translate(x, y),
  Turn: (ctx, { degrees }) => ctx.rotate((degrees * Math.PI) / 180),
  Scale: (ctx, { wide, tall }) => ctx.scale(wide, tall),
  Opacity(ctx, { amount }) {
    ctx.globalAlpha = Math.min(Math.max(amount, 0), 1);
  },
  Circle(ctx, step) {
    if (step.radius > 0) shape(ctx, step, () => ctx.arc(0, 0, step.radius, 0, 2 * Math.PI));
  },
  Rectangle: (ctx, step) => shape(ctx, step, () => ctx.rect(-step.width / 2, -step.height / 2, step.width, step.height)),
  Oval(ctx, step) {
    if (step.width > 0 && step.height > 0) shape(ctx, step, () => ctx.ellipse(0, 0, step.width / 2, step.height / 2, 0, 0, 2 * Math.PI));
  },
  Line(ctx, step) {
    if (step.thickness <= 0) return;
    ctx.beginPath();
    ctx.moveTo(0, 0);
    ctx.lineTo(step.x, step.y);
    stroke(ctx, step);
  },
  Text(ctx, step) {
    if (step.size <= 0) return;
    ctx.save();
    ctx.scale(1, -1);
    const style = (step["italic?"] ? "italic " : "") + (step.weight === "Bold" ? "bold " : "");
    ctx.font = `${style}${step.size}px ${FACES[step.face] ?? FACES.Sans}`;
    ctx.textAlign = step.anchor.toLowerCase();
    ctx.textBaseline = "middle";
    if (step.fill) ctx.fillStyle = css(step.fill);
    const lines = step.words.split("\n");
    for (const [i, line] of lines.entries()) {
      const y = (i - (lines.length - 1) / 2) * 1.2 * step.size;
      if (step.fill) ctx.fillText(line, 0, y);
      if (step.outline) stroke(ctx, step.outline, "strokeText", line, 0, y);
    }
    ctx.restore();
  },
  Polygon(ctx, step) {
    const { points } = step;
    if (points.length < 3) return;
    shape(ctx, step, () => {
      ctx.moveTo(...points[0]);
      for (const p of points.slice(1)) ctx.lineTo(...p);
      ctx.closePath();
    });
  },
  Curve(ctx, step) {
    const { points } = step, n = points.length;
    if (n < 3) return;
    shape(ctx, step, () => {
      ctx.moveTo(...points[0]);
      for (const i of points.keys()) {
        const [p0, p1, p2, p3] = [n - 1, 0, 1, 2].map((x) => points[(i + x) % n]);
        const toward = (at, from, to, by) => [0, 1].map((k) => at[k] + ((to[k] - from[k]) / 6) * by);
        ctx.bezierCurveTo(...toward(p1, p0, p2, 1), ...toward(p2, p1, p3, -1), ...p2);
      }
      ctx.closePath();
    });
  },
};

const EVERY = 1000 / 60;

/** What the pictures of a block pass their ticks by: a tick comes to all of
 * them once each waits for it and none is held. */
class Clock {
  members = new Set();
  waiting = new Set();
  held = 0;
  began = performance.now();

  /** Has a tick come when it can. */
  arm() {
    clearTimeout(this.timer);
    if (this.members.size === 0 || this.waiting.size < this.members.size || this.held > 0) return;
    const since = performance.now() - this.began;
    this.timer = setTimeout(() => this.tick(), Math.ceil(since / EVERY) * EVERY - since);
  }

  tick() {
    const all = [...this.waiting];
    this.waiting.clear();
    for (const picture of all) picture.tickCame();
  }

  wait(picture) {
    this.waiting.add(picture);
    this.arm();
  }

  leave(picture) {
    this.members.delete(picture);
    this.waiting.delete(picture);
    this.arm();
  }

  hold(by) {
    this.held += by;
    this.arm();
  }
}

const NOTHING = { open: true, keys: [], keysPressed: [], x: 0, y: 0, down: false, pressed: false, controllers: [] };

/** A picture's program and its display. Its `page` is told what it shows and
 * that it is over (`done`). A page that has them is told four things more:
 * `wrote`, each text as it is written, with 1 for the standard output and 2
 * for the standard error, which is not in `done` then; `staged`, the size of
 * each new stage; `reads`, that the program waits for standard input, with
 * what goes on with it; and `fetches`, the locales whose files it waits for,
 * with the same. */
class Picture {
  held = new Set();
  struck = new Set();
  pointer = { x: 0, y: 0 };
  isDown = false;
  isPressed = false;
  pads = new Pads();

  isStopped = false;
  isPaused = false;
  hasLeft = false;
  /** Whether the program ends to run again from its start, for a seek back. */
  isAgain = false;
  /** Whether the program waits for the input of a tick. */
  isAsking = false;

  stage = { width: 0, height: 0 };
  last = null;
  tick = 0;
  /** The inputs of its ticks so far, those before `settled` given live. */
  seen = [];
  settled = 0;
  /** The tick sought. No frame before it is drawn, the last of them is kept. */
  from = 0;
  undrawn = null;

  sounds = new Sounds();
  told = [];
  retells = false;

  output = "";
  /** What a goal is compared with. */
  asked = 0;
  first = null;
  shown = null;
  later = null;
  isCompared = false;

  /** Of the two beside a goal that moves: the reader's, for both, the one
   * whose input the goal's follows, and the comparison of the two. */
  judge = null;
  lead = null;
  beside = null;

  constructor(nomi, clock, { image, context, page, goal }) {
    Object.assign(this, { nomi, clock, image, ctx: context, page, goal });
    clock.members.add(this);
    clock.arm();
    this.isOver = new Promise((done) => (this.done = done));
  }

  // What the page's reader does.

  events() {
    const number = (x) => (typeof x === "number" ? x : 0);
    return {
      key: (code, down) => typeof code === "string" && this.keyed(code, !!down),
      pointer: (x, y) => this.pointed(number(x), number(y)),
      button: (down) => this.clicked(!!down),
      pads: (list) => this.pads.report(list, this.isPaused),
      letGo: () => this.letGo(),
      resize: (w, h) => this.resize(Math.trunc(number(w)), Math.trunc(number(h))),
      pause: () => this.pause(),
      resume: () => this.resume(),
      seek: (tick) => this.seek(Math.trunc(number(tick))),
      stop: () => this.stop(),
    };
  }

  keyed(code, down) {
    if (code === "" || this.isPaused) return;
    if (down && !this.held.has(code)) this.struck.add(code);
    this.held[down ? "add" : "delete"](code);
  }

  pointed(x, y) {
    const at = fit(this.ctx.canvas, this.stage);
    if (at.scale > 0) this.pointer = { x: (x - at.x) / at.scale, y: (at.y - y) / at.scale };
  }

  clicked(down) {
    if (this.isPaused) return;
    this.isDown = down;
    if (down) this.isPressed = true;
  }

  letGo() {
    this.held.clear();
    this.isDown = false;
  }

  resize(width, height) {
    if (width <= 0 || height <= 0) return;
    Object.assign(this.ctx.canvas, { width, height });
    if (this.last) draw(this.ctx, this.last);
  }

  pause() {
    if (this.isStopped || this.isPaused) return;
    this.isPaused = true;
    this.retells = true;
    this.letGo();
    this.clock.hold(1);
  }

  resume() {
    if (!this.isPaused) return;
    this.isPaused = false;
    if (this.isStopped) return;
    this.clock.hold(-1);
    this.wake();
  }

  seek(tick) {
    if (this.isStopped) return;
    this.from = Math.max(tick, 0);
    this.settled = Math.min(this.settled, this.from);
    if (this.from < this.tick) this.isAgain = true;
    this.pause();
    this.wake();
  }

  stop() {
    if (this.isStopped) return;
    this.isStopped = true;
    if (this.isPaused) this.clock.hold(-1);
    this.leave();
    this.wake();
  }

  leave() {
    this.hasLeft = true;
    this.clock.leave(this);
  }

  // Its input.

  /** Goes on with a program that waits for an input, when there is one. */
  wake() {
    if (!this.isAsking) return;
    this.clock.waiting.delete(this);
    const input = this.nextInput();
    if (input) this.step(input);
  }

  tickCame() {
    this.step(this.isStopped || this.isAgain ? { ...NOTHING, open: false } : this.answer(true));
  }

  /** The input of the program's next tick, or null when it waits. */
  nextInput() {
    if (this.isStopped || this.isAgain) return { ...NOTHING, open: false };
    if (this.tick < this.from) return this.answer(false);
    this.showUndrawn();
    if (!this.isPaused) this.clock.wait(this);
    return null;
  }

  answer(isLive) {
    const { lead } = this;
    const isOver = lead && (lead.hasLeft || (isLive && lead.isAgain));
    const input = isOver ? NOTHING : (lead ?? this).inputAt(this.tick, isLive);
    this.tick++;
    return input;
  }

  inputAt(n, isLive) {
    if (!isLive) {
      if (n === this.seen.length) this.seen.push(NOTHING);
      return this.seen[n] ?? NOTHING;
    }
    if (n < this.settled) return this.seen[n];
    const input = {
      open: true,
      keys: [...this.held].sort(),
      keysPressed: [...this.struck].sort(),
      ...this.pointer,
      down: this.isDown,
      pressed: this.isPressed,
      controllers: this.pads.read(),
    };
    this.struck.clear();
    this.isPressed = false;
    if (n <= this.seen.length) {
      this.seen.length = n;
      this.seen.push(input);
      this.settled = n + 1;
    }
    return input;
  }

  // Its program.

  start() {
    try {
      this.nomi.ask({ op: "picture-start", key: this.image.key });
    } catch (error) {
      return this.broke(error);
    }
    this.step(null);
  }

  /** Runs the program until it waits, with `input` for the tick it asks for. */
  step(input) {
    clearTimeout(this.timer);
    try {
      do input = this.pump(input);
      while (input);
    } catch (error) {
      this.broke(error);
    }
  }

  /** The module stopped, and holds no program any more. */
  broke(error) {
    this.isGone = true;
    this.over(`the program stopped the Nomi runtime: ${error.message}`);
  }

  /** The input for the next step, when there is one now. */
  pump(input) {
    if (input) {
      this.isAsking = false;
      if (input.open) this.output = "";
    }
    const ran = this.nomi.ask({ op: "picture-pump", key: this.image.key, input });
    for (const [kind, text] of ran.shown ?? []) this[kind](text);
    if (ran.over) {
      this.ended(ran);
      return null;
    }
    if (ran.reads) this.page.reads(() => this.step(null));
    if (ran.fetches?.length) this.page.fetches(ran.fetches, () => this.step(null));
    if (ran.waits && !this.isAsking) {
      this.isAsking = true;
      if (++this.asked === TICKS + 1) this.later = this.shown;
    }
    if (ran.again || ran.idle != null) this.timer = setTimeout(() => this.step(null), ran.idle ?? 0);
    return this.isAsking ? this.nextInput() : null;
  }

  ended({ error, status }) {
    const isAgain = this.isAgain && !this.isStopped;
    this.isAgain = false;
    if (!isAgain) return this.over(error, status);
    // Its main runs again from its start, for a seek back.
    Object.assign(this, { undrawn: null, tick: 0, output: "", asked: 0, first: null, shown: null, later: null });
    this.isAsking = false;
    this.sounds.now = [];
    this.judge?.beside.restart();
    this.start();
  }

  over(error, status) {
    this.isAsking = false;
    this.leave();
    this.showUndrawn();
    this.stop();
    this.page.drawn();
    if (!error) this.compare(true);
    this.judge?.beside.end();
    // The page ends a picture that has tests, with what they say.
    if (!this.image.tests && !this.isGone) this.nomi.ask({ op: "picture-end", key: this.image.key });
    this.page.done({ output: this.output, error, status });
    this.done();
  }

  // What it shows, each by the name the module gives it.

  written(text) {
    this.wrote(1, text);
  }

  warned(text) {
    this.wrote(2, text);
  }

  wrote(to, text) {
    if (this.page.wrote) this.page.wrote(to, text);
    else this.output += text;
  }

  frame(text) {
    const frame = frameOf(text);
    this.first ??= frame;
    this.shown = frame;
    if (!this.isAgain) {
      this.undrawn = frame;
      if (this.tick >= this.from) this.showUndrawn();
    }
    this.compare(false);
  }

  sounding(text) {
    if (!this.isStopped && !this.isAgain) this.sounds.say(text);
  }

  sound(text) {
    if (this.isStopped || this.lead || !this.page.sound) return;
    this.page.sound(soundOf(text));
  }

  showUndrawn() {
    const frame = this.undrawn;
    if (!frame) return;
    this.undrawn = null;
    const { width, height } = frame.stage;
    if (width !== this.stage.width || height !== this.stage.height) this.page.staged?.(width, height);
    this.stage = frame.stage;
    this.last = frame;
    draw(this.ctx, frame);
    this.tell();
    this.page.presented(this.tick, this.output);
    if (!this.judge) return;
    this.judge.beside.shown(this !== this.judge, this.tick, frame);
    this.judge.compare(false);
  }

  /** Tells the page what sounds now and did not before. */
  tell() {
    if (this.lead || !this.page.sounds || this.isStopped || this.hasLeft || this.isPaused) return;
    const reset = this.retells;
    if (reset) this.told = [];
    this.retells = false;
    const now = this.sounds.now;
    const start = now.filter((x) => !this.told.includes(x.id)).map(({ id, began, voices }) => ({ id, began, voices }));
    const stop = this.told.filter((id) => !now.some((x) => x.id === id));
    this.told = now.map((x) => x.id);
    if (stop.length > 0 || start.length > 0) this.page.sounds({ tick: this.tick, reset, stop, start });
  }

  /** Tells the page how it compares with its goal, as soon as that is known
   * (`pageScreen.compare` in cmd/nomi-draw). */
  compare(isOver) {
    if (!this.goal) return;
    const yours = { first: this.first ?? frameOf(""), later: this.later };
    if (this.beside) {
      const verdict = this.beside.verdict();
      if (verdict) return this.page.compared({ frame: yours.first.text, ...verdict });
      if (!isOver || this.beside.end()) return;
    } else if (this.isCompared || (!isOver && !this.first)) return;
    this.isCompared = true;
    this.page.compared(judge(this.goal, yours));
  }
}

/** The one sound that a program hands over, from the text the module gives. */
export function soundOf(text) {
  const [seconds, ...voices] = text.trimEnd().split("\n");
  return { voices: voicesOf(voices.map(read)), seconds: read(seconds.slice("seconds: ".length)) };
}

/** The pictures that run, one block's at a time, and when they are over. */
let live = { pictures: [], over: Promise.resolve() };

/** Starts a block's pictures and answers, for each, what the page calls with
 * what its reader does, or null for one that does not start (`draw` in
 * cmd/nomi-draw, whose `image` is here what `nomiBuildPicture` gives). */
export function start(nomi, pictures) {
  const clock = new Clock();
  const all = pictures.map(({ goal, later, ...of }) => {
    try {
      return new Picture(nomi, clock, { ...of, goal: typeof goal === "string" ? goalOf(goal, later) : null });
    } catch (error) {
      of.page.done({ output: "", error: error.message });
      return null;
    }
  });
  const started = all.filter((x) => x);
  const reader = started.findLast((x) => x.goal);
  if (reader && started.length > 1) {
    reader.beside = new InStep();
    for (const picture of started) {
      picture.judge = reader;
      if (picture !== reader) picture.lead = reader;
    }
  }
  const before = live;
  live = { pictures: started, over: Promise.all(started.map((x) => x.isOver)) };
  for (const picture of before.pictures) picture.stop();
  before.over.then(() => started.forEach((x) => x.start()));
  return all.map((x) => x?.events() ?? null);
}
