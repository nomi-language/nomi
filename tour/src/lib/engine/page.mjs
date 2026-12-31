// What the site's worker (../run-worker.js) and its build (prehighlight.mjs)
// call, over the module of rust/nomi-web. Go's cmd/nomi-wasm and cmd/nomi-draw
// have the same functions by the same names, so one script can drive either.

import { draw, soundOf, start } from "./display.mjs";
import { frameOf, goalOf, judge } from "./frame.mjs";
import { Nomi } from "./module.mjs";

/** Loads the module from its bytes, and puts its functions on `on`, the
 * worker's own scope. */
export async function install(source, on = globalThis) {
  const nomi = await Nomi.load(source);
  Object.assign(on, functionsOf(nomi));
  return nomi;
}

/** Draws a recorded frame's text on a context, or says why it is none. */
export function still(context, text) {
  try {
    draw(context, frameOf(text));
    return "";
  } catch (error) {
    return error.message;
  }
}

export function functionsOf(nomi) {
  let pictures = 0;
  const run = (source) => {
    const { seen, ...ran } = nomi.ask({ op: "run", source });
    return { ran, seen };
  };

  /** Runs a goal lesson where the page cannot draw. */
  const runForFrame = (source, first, later) => {
    let goal;
    try {
      goal = goalOf(first, later);
    } catch (error) {
      return { output: "", error: error.message };
    }
    const { ran, seen } = run(source);
    const yours = { first: frameOf(seen?.frame ?? ""), later: seen?.later == null ? null : frameOf(seen.later) };
    return { ...ran, ...judge(goal, yours) };
  };

  return {
    /** Has std ready, which the first run needs. */
    nomiWarm: () => nomi.ask({ op: "warm" }),

    nomiRun(source, mode = "", goal = "", later = "") {
      if (mode === "tests") return nomi.ask({ op: "tests", source });
      return mode === "frame" ? runForFrame(source, goal, later) : run(source).ran;
    },
    /** Runs a program that hands over one sound, for `{ sound }` or `{ error }`. */
    nomiSoundOf(source) {
      const { ran, seen } = run(source);
      if (ran.error) return { error: ran.error };
      return seen?.sound ? { sound: soundOf(seen.sound) } : { error: "it plays no sound" };
    },
    nomiRunStdlibTest: (module, source, context = "") => nomi.ask({ op: "reference", module, source, context }),
    nomiTool: (source, module, name) => nomi.ask({ op: "tool", source, package: module, name }),
    nomiFormat: (source) => nomi.ask({ op: "format", source }),
    nomiFormatTestBody: (source) => nomi.ask({ op: "format-test", source }),

    nomiSemTokens: (source) => JSON.stringify(nomi.ask({ op: "tokens", source })),
    nomiSemTokensIn: (source, ...files) => JSON.stringify(nomi.ask({ op: "tokens", source, files })),
    nomiHover: (source, line, col) => nomi.ask({ op: "hover", source, file: "main.nomi", line, col }),
    nomiHoverIn: (source, file, line, col) => nomi.ask({ op: "hover", source, file, line, col }),
    nomiCompleteIn: (source, file, line, col) => JSON.stringify(nomi.ask({ op: "complete", source, file, line, col })),

    /** Compiles a block that draws. Its `image` is what `draw` starts it from:
     * the module holds the program itself, by the key. */
    nomiBuildPicture(source) {
      const key = ++pictures;
      const built = nomi.ask({ op: "picture", key, source });
      return built.key ? { ...built, image: { key, tests: built.tests }, files: {}, dir: "" } : built;
    },
    nomiPictureEnd: (key, output, stopped) => nomi.ask({ op: "picture-end", key, output, stopped }),

    nomiDrawRunner: {
      draw: (all) => start(nomi, all),
      still,
    },
  };
}
