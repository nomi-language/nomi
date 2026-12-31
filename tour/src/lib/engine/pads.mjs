// The controllers of a reader, as the page reads them, and what a program is
// told of them (internal/stdcanvas/controllers.go).

/** How far a stick is from its rest before it counts. */
const REST = 0.15;

/** The buttons that are the triggers, which are told as numbers. */
const LEFT = 6, RIGHT = 7;

function stick(x, y) {
  const known = (v) => (Number.isFinite(v) ? v : 0);
  const [right, up] = [known(x), 0 - known(y)];
  const far = Math.hypot(right, up);
  if (far <= REST) return [0, 0];
  const scale = Math.min((far - REST) / (1 - REST), 1) / far;
  return [right * scale, up * scale];
}

const trigger = (x) => (x > 0 ? Math.min(x, 1) : 0);

export class Pads {
  now = [];
  struck = new Map();

  /** Takes what the page read. No button counts as pressed while `isQuiet`. */
  report(list, isQuiet) {
    const read = [...(list ?? [])].filter((x) => typeof x?.index === "number" && x.mapping === "standard");
    const now = read.sort((a, b) => a.index - b.index);
    for (const pad of isQuiet ? [] : now) {
      const before = this.now.find((x) => x.index === pad.index)?.pressed ?? [];
      const struck = this.struck.get(pad.index) ?? new Set();
      for (const button of buttonsOf(pad)) if (!before[button]) struck.add(button);
      this.struck.set(pad.index, struck);
    }
    this.now = now;
  }

  /** The controllers for a tick, with the buttons pressed since the last. */
  read() {
    const out = this.now.map((pad) => {
      const { index: slot, axes = [], values = [] } = pad;
      return {
        slot,
        axes: [...stick(axes[0], axes[1]), ...stick(axes[2], axes[3]), trigger(values[LEFT]), trigger(values[RIGHT])],
        buttons: buttonsOf(pad),
        pressed: [...(this.struck.get(slot) ?? [])].sort((a, b) => a - b),
      };
    });
    this.struck.clear();
    return out;
  }
}

const buttonsOf = ({ pressed = [] }) => [...pressed.keys()].filter((i) => pressed[i] && i !== LEFT && i !== RIGHT);
