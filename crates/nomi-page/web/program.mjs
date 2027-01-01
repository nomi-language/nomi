// Runs a program that `nomi build --web` wrote, where it runs: in its worker,
// or on the page's own thread. The scripts beside this one run the pictures of
// nomi-lang.org too, and a program is stepped as one of those, whether or not
// it draws (display.mjs). One whose exported functions the page calls is
// stepped here.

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
 * does. In the mode "call" the page calls what the program exports.
 */
export async function runProgram(init, post, requestLine) {
  const nomi = await Nomi.load(init.module);
  nomi.start();
  put(nomi.wasi, "app.image", init.image);
  if (init.mode === "call") return serve(nomi, init, post);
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
      fetches(tags, go) {
        fetchLocales(nomi, init, tags, (request) => {
          if (isOver) return;
          nomi.ask(request);
          go();
        });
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

/**
 * Starts the program for the page to call what it exports, and hands
 * `globalThis.nomiServe` its `exports` and the function that calls one, or the
 * `error` of a program that did not start. The page's script makes one call at
 * a time. The program's tasks go on between two calls.
 */
async function serve(nomi, init, post) {
  let timer, settle, broken;
  const ask = (request) => {
    try {
      return broken ?? nomi.ask(request);
    } catch (error) {
      const why = STOPPED + error.message;
      broken = { error: why, answer: { error: why } };
      return broken;
    }
  };
  const step = () => {
    clearTimeout(timer);
    const { shown = [], fetches = [], answer, again, idle } = ask({ op: "serve-pump" });
    for (const [kind, text] of shown) post({ type: "output", fd: kind === "warned" ? 2 : 1, text });
    fetchLocales(nomi, init, fetches, (request) => {
      ask(request);
      step();
    });
    if (answer) settle(answer);
    if (again || idle != null) timer = setTimeout(step, idle ?? 0);
  };
  const answer = (request) =>
    new Promise((done, failed) => {
      settle = ({ ok, error }) => (error === undefined ? done(ok) : failed(new Error(error)));
      const { error } = ask(request);
      if (error === undefined) step();
      else settle({ error });
    });
  try {
    await answer({ op: "serve", args: init.args, env: init.env });
  } catch ({ message }) {
    return globalThis.nomiServe({ error: message });
  }
  const exports = JSON.stringify(ask({ op: "exports" }));
  globalThis.nomiServe({ exports, call: (name, args) => answer({ op: "call", name, args }) });
}

/**
 * Fetches the file of each locale of `tags`, which a step of the program has
 * asked for, from the folder that the page names or from the one beside
 * `app.wasm`. It calls `came` with the request that gives the program what came.
 */
function fetchLocales(nomi, { locales = "locales/", url }, tags, came) {
  for (const tag of tags) {
    const op = "locale";
    fetched(new URL(`${tag}.nomil`, new URL(locales, url)).href).then(
      (data) => {
        put(nomi.wasi, "locale", data);
        came({ op, tag });
      },
      ({ message }) => came({ op, tag, error: message }),
    );
  }
}

async function fetched(href) {
  const response = await fetch(href);
  if (!response.ok) throw new Error(`fetching ${href}: HTTP ${response.status}`);
  return new Uint8Array(await response.arrayBuffer());
}

/** Every file that the program's file system holds, by its path. */
function filesOf(nomi) {
  const out = {};
  const { files = [] } = nomi.ask({ op: "files" });
  files.forEach((path, i) => (out[path] = taken(nomi.wasi, `files/${i}`)));
  return out;
}
