// Runs a program that `nomi build --web` wrote, where it runs: in its worker,
// or on the page's own thread. The scripts beside this one run the pictures of
// nomi-lang.org too, and a program is stepped as one of those, whether or not
// it draws (display.mjs).

import { Nomi } from "./module.mjs";
import { start } from "./display.mjs";
import { put, taken } from "./wasi.mjs";

const STOPPED = "the program stopped the Nomi runtime: ";

/**
 * Runs the program that `init` starts to its end, and posts what it writes and
 * how it ended through `post`. `requestLine` answers the next line of standard
 * input, or null at its end, when `init.stdinKind` is "callback". A page that
 * hands over a canvas sets `globalThis.nomiDisplay` to its `context` and a
 * `stage` function first, and finds there what it calls with what its reader
 * does.
 */
export async function runProgram(init, post, requestLine) {
  if (init.mode === "call") {
    // The engine runs a program's `main` and has no way to call the rest.
    return post({ type: "failed", message: "load: this engine cannot call a program's exported functions; run() runs its main" });
  }
  const nomi = await Nomi.load(init.module);
  nomi.start();
  put(nomi.wasi, "app.image", init.image);
  const files = Object.entries(init.files ?? {});
  files.forEach(([, data], i) => put(nomi.wasi, `files/${i}`, data));
  const screen = globalThis.nomiDisplay;
  const end = (status, fatal, more) => {
    post({ type: "exit", code: status, ...(fatal ? { fatal } : {}), ...more });
  };
  try {
    const { error } = nomi.ask({
      op: "program",
      args: init.args,
      env: init.env,
      files: files.map(([path]) => path),
      input: init.stdinText,
      reads: init.stdinKind === "callback",
      draws: Boolean(screen),
    });
    if (error) return end(2, error);
  } catch (error) {
    return end(2, STOPPED + error.message);
  }
  let isOver = false, isAsked = false;
  const over = new Promise((done) => {
    const page = {
      wrote: (fd, text) => post({ type: "output", fd, text }),
      staged: (width, height) => screen.stage?.(width, height),
      async reads(go) {
        if (isAsked) return;
        isAsked = true;
        const line = await requestLine().catch(() => null);
        isAsked = false;
        if (isOver) return;
        nomi.ask({ op: "line", line: line == null ? null : `${line}\n` });
        go();
      },
      drawn() {},
      presented() {},
      done(ran) {
        isOver = true;
        done(ran);
      },
    };
    const [events] = start(nomi, [{ image: { key: 0 }, context: screen?.context, page }]);
    if (screen) Object.assign(screen, events);
  });
  const { error, status } = await over;
  // An engine that stopped has no status, and holds no files any more.
  if (status === undefined) return end(2, error);
  end(status, error, { files: filesOf(nomi) });
}

/** Every file that the program's file system holds, by its path. */
function filesOf(nomi) {
  const out = {};
  const { files = [] } = nomi.ask({ op: "files" });
  files.forEach((path, i) => (out[path] = taken(nomi.wasi, `files/${i}`)));
  return out;
}
