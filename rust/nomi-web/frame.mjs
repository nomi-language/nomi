// What a program shows, read from the text that the module writes of it
// (`src/text.rs`): a frame's stage and steps, and voices. And how one frame
// differs from another, in the sentences of internal/stdcanvas/compare.go.

const ESCAPES = { n: "\n", t: "\t", r: "\r", a: "\x07", b: "\b", f: "\f", v: "\v" };

/** The value of a text in Nomi's syntax. A struct is an object with the name
 * of its type as `is`, a variant of no field its name, and None null. */
export function read(text) {
  let at = 0;
  const fail = (what) => new Error(`column ${at + 1}: ${what}`);
  const take = (what) => {
    if (!text.startsWith(what, at)) throw fail(`no ${JSON.stringify(what)}`);
    at += what.length;
  };
  const match = (of) => {
    of.lastIndex = at;
    const found = of.exec(text);
    if (found) at = of.lastIndex;
    return found?.[0];
  };
  const list = (end, item) => {
    const out = [];
    while (text[at] !== end) {
      if (out.length > 0) take(", ");
      out.push(item());
    }
    at++;
    return out;
  };
  const value = () => {
    const first = text[at];
    if (first === '"') {
      const quoted = match(/"(?:[^"\\]|\\.)*"/y);
      if (!quoted) throw fail("a string has no end");
      return quoted.slice(1, -1).replace(/\\(?:x(..)|u(....)|U(.{8})|(.))/g, (_, x, u, U, c) => (c ? (ESCAPES[c] ?? c) : String.fromCodePoint(parseInt(x ?? u ?? U, 16))));
    }
    if (first === "[" || first === "(") {
      at++;
      return list(first === "[" ? "]" : ")", value);
    }
    const number = match(/-?(?:\d[\d.]*(?:e[+-]?\d+)?|Infinity|inf)/y);
    if (number) return /[Ii]nf/.test(number) ? (number[0] === "-" ? -Infinity : Infinity) : Number(number);
    const name = match(/[A-Za-z]\w*/y);
    if (!name) throw fail("no value");
    if (name === "True" || name === "False") return name === "True";
    if (name === "None") return null;
    if (name === "NaN") return NaN;
    if (name === "Some") {
      take("(");
      const inner = value();
      take(")");
      return inner;
    }
    if (text[at] !== "{") return name;
    at++;
    const out = { is: name };
    list("}", () => {
      const field = match(/\w+\??/y);
      take(": ");
      out[field] = value();
    });
    return out;
  };
  const out = value();
  if (at !== text.length) throw fail("more after the value");
  return out;
}

/** A frame of its text, whose steps have their own as `text`. */
export function frameOf(text) {
  const lines = text.replace(/\n$/, "").split("\n");
  const at = (line, i) => {
    try {
      return read(line);
    } catch (error) {
      throw new Error(`line ${i + 1}: ${error.message}`);
    }
  };
  if (text === "") return { text, stage: { width: 0, height: 0 }, steps: [] };
  const [stage, ...steps] = lines.map((line, i) => {
    const step = at(line, i);
    return typeof step === "string" ? { is: step, text: line } : { ...step, text: line };
  });
  if (stage.is !== "Stage") throw new Error("line 1: no stage");
  return { text: lines.join("\n") + "\n", stage, steps };
}

/** The voices of a sound as the page plays them. */
export function voicesOf(voices) {
  return voices.map(({ start, length, source, hertz, slide_to: slideTo, volume, gains }) => ({
    start, length, source, slideTo, volume, gains,
    ...(source === "noise" ? {} : { hertz }),
  }));
}

/** What sounds now, of what the program said before: `say` gives each sound
 * that goes on its id and answers the ones that started. */
export class Sounds {
  now = [];
  last = 0;

  say(text) {
    const before = [...this.now];
    const started = [];
    this.now = text.split("\n").slice(0, -1).map((line) => {
      const i = before.findIndex((x) => x?.text === line);
      if (i >= 0) {
        const kept = before[i];
        delete before[i];
        return kept;
      }
      const { began, voices } = read(line);
      const sound = { id: ++this.last, text: line, began, voices: voicesOf(voices) };
      started.push(sound);
      return sound;
    });
    return started;
  }
}

const near = (a, b) => Math.abs(a - b) < 1e-6;
const allNear = (a, b) => a.length === b.length && a.every((x, i) => near(x, b[i]));
const isPoints = (step) => step.is === "Polygon" || step.is === "Curve";
const SHAPES = new Set(["Circle", "Rectangle", "Line", "Text", "Polygon", "Oval", "Curve"]);

/** The steps of a frame that draw, each with where it is, how large and how
 * turned, and how solid. */
function shapesOf(steps) {
  let [a, b, c, d, e, f, opacity] = [1, 0, 0, 1, 0, 0, 1];
  const saved = [], shapes = [];
  for (const step of steps) {
    if (step.is === "Save") saved.push([a, b, c, d, e, f, opacity]);
    else if (step.is === "Restore") [a, b, c, d, e, f, opacity] = saved.pop() ?? [a, b, c, d, e, f, opacity];
    else if (step.is === "Move") [e, f] = [a * step.x + c * step.y + e, b * step.x + d * step.y + f];
    else if (step.is === "Turn") {
      const sin = Math.sin((step.degrees * Math.PI) / 180), cos = Math.cos((step.degrees * Math.PI) / 180);
      [a, b, c, d] = [a * cos + c * sin, b * cos + d * sin, c * cos - a * sin, d * cos - b * sin];
    } else if (step.is === "Scale") [a, b, c, d] = [a * step.wide, b * step.wide, c * step.tall, d * step.tall];
    else if (step.is === "Opacity") opacity = step.amount;
    else if (SHAPES.has(step.is)) {
      const scale = Math.sqrt(Math.abs(a * d - b * c));
      const turn = [a, b, c, d].map((x) => (scale > 0 ? x / scale : x));
      const [x, y] = (isPoints(step) && step.points[0]) || [0, 0];
      shapes.push({ step, x: a * x + c * y + e, y: b * x + d * y + f, scale, turn, opacity });
    } else throw new Error(`no step ${step.is}`);
  }
  return shapes;
}

function sizes({ step, scale }) {
  const own = {
    Circle: () => [step.radius],
    Rectangle: () => [step.width, step.height],
    Oval: () => [step.width, step.height],
    Line: () => [Math.hypot(step.x, step.y), step.thickness],
    Text: () => [step.size],
    Polygon: () => box(step.points),
    Curve: () => box(step.points),
  }[step.is]();
  if (step.outline) own.push(step.outline.thickness);
  return own.map((x) => x * scale);
}

function box(points) {
  if (points.length === 0) return [0, 0];
  return [0, 1].map((i) => Math.max(...points.map((p) => p[i])) - Math.min(...points.map((p) => p[i])));
}

const colors = ({ step, opacity }) =>
  JSON.stringify([step.is === "Line" ? step.color : step.fill, step.outline?.color ?? null, Math.round(opacity * 1e6)]);

const isSame = (w, g) =>
  w.step.text === g.step.text && near(w.x, g.x) && near(w.y, g.y) && near(w.scale, g.scale) && allNear(w.turn, g.turn) && near(w.opacity, g.opacity);

function isReordered(want, got) {
  const left = [...got];
  for (const w of want) {
    const i = left.findIndex((g) => isSame(w, g));
    if (i < 0) return false;
    left.splice(i, 1);
  }
  return !want.every((w, i) => isSame(w, got[i]));
}

/** Whether `yours` is the picture `goal`, and else the first way it differs,
 * or "" when no sentence says that. */
export function compare(goal, yours) {
  if (goal.text === yours.text) return { same: true, difference: "" };
  const differs = (difference) => ({ same: false, difference });
  if (goal.stage.text !== yours.stage.text) return differs("");
  const want = shapesOf(goal.steps), got = shapesOf(yours.steps);
  if (want.length !== got.length) return differs("Your picture has a different number of shapes.");
  if (isReordered(want, got)) return differs("Your shapes are right, but in a different order.");
  for (const [i, w] of want.entries()) {
    const g = got[i];
    if (w.step.is !== g.step.is) return differs("A shape is a different kind of shape.");
    if (!allNear(sizes(w), sizes(g))) return differs("A shape is a different size.");
    if (colors(w) !== colors(g)) return differs("A shape is a different color.");
    if (!near(w.x, g.x) || !near(w.y, g.y)) return differs("A shape is in a different place.");
    if (w.step.face !== g.step.face) return differs("Some words are in a different kind of font.");
    if (w.step.weight !== g.step.weight) return differs("Some words are a different weight.");
    if (w.step["italic?"] !== g.step["italic?"]) return differs("Some words slant differently.");
    if (w.step.anchor !== g.step.anchor) return differs("Some words are anchored at a different edge.");
    if (w.step.text !== g.step.text || !allNear(w.turn, g.turn)) return differs("");
  }
  return differs("");
}

/** The tick whose frame is a recorded run's later one. */
export const TICKS = 30;

/** The sentence for a picture that starts as its goal does. */
const startsRight = (difference) =>
  "It starts right, but a moment later " + (difference ? difference[0].toLowerCase() + difference.slice(1) : "your picture is not the same.");

/** The goal of a lesson: its solution's first frame, and its later one. */
export function goalOf(first, later) {
  const of = (text, what) => {
    try {
      return frameOf(text);
    } catch (error) {
      throw new Error(`the goal${what} is no frame: ${error.message}`);
    }
  };
  return { first: of(first, ""), later: later ? of(later, "'s later frame") : null };
}

/** How what a run showed compares with its goal, as the page has it. */
export function judge(goal, yours) {
  const frame = yours.first.text;
  const { same, difference } = compare(goal.first, yours.first);
  if (!same || !goal.later) return { frame, matches: same, difference, tick: 0 };
  if (!yours.later) {
    return { frame, matches: false, difference: "It starts right, but your picture should keep moving, and it stops.", tick: TICKS };
  }
  const later = compare(goal.later, yours.later);
  if (later.same) return { frame, matches: true, difference: "", tick: 0 };
  return { frame, matches: false, difference: startsRight(later.difference), tick: TICKS };
}

/** Compares a run with its goal's program, which runs beside it, by the frames
 * the two show at each tick (`InStep` in compare.go). */
export class InStep {
  waiting = null;
  untold = null;
  hasAgreed = false;
  hasMatched = false;
  isTold = false;
  isOver = false;

  shown(isGoal, tick, frame) {
    if (this.isOver || this.untold) return;
    const before = this.waiting;
    if (before?.tick !== tick) {
      this.waiting = { isGoal, tick, frame };
      return;
    }
    if (before.isGoal === isGoal) return;
    this.waiting = null;
    const { same, difference } = isGoal ? compare(frame, before.frame) : compare(before.frame, frame);
    if (same && !this.hasMatched && tick >= TICKS) {
      this.hasMatched = true;
      this.untold = { matches: true, difference: "", tick };
    } else if (same) this.hasAgreed = true;
    else this.untold = { matches: false, difference: this.hasAgreed && !this.hasMatched ? startsRight(difference) : difference, tick };
  }

  /** A verdict that the page was not told yet. */
  verdict() {
    const out = this.untold;
    this.untold = null;
    if (out) {
      this.isTold = true;
      this.isOver = !out.matches;
    }
    return out;
  }

  /** Forgets the frame that waits, for a program that runs again. */
  restart() {
    this.waiting = null;
  }

  /** Whether the page was told one, after which there is none. */
  end() {
    this.isOver = true;
    this.untold = null;
    return this.isTold;
  }
}
