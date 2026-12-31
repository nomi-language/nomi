// Post-build SSR highlighting: rewrite Nomi code blocks in
// the built dist/ HTML to highlighted markup, so the page arrives highlighted
// (no flash before the client enhances). Runs in plain Node — the same engine as
// the client (web-tree-sitter grammar + queries/highlights.scm + the analyzer's
// nomiSemTokens + highlight.mjs) — so it sidesteps the Vite/wasm SSR bundling
// that blocked doing this inside Astro. Invoked by `npm run build`.
//
//   node prehighlight.mjs [dist-dir]
//
// - language-nomi (static): emit the final <pre class="nomi-tour"> directly,
//   inside the chip wrapper the client's highlightStatic gives it.
// - language-nomi-run / language-nomi-test (runnable): keep <pre><code> (the
//   client still finds + turns it into the editor) but highlight inside. A
//   block of several files is the <pre> inside its static view
//   (rehype-shiki.mjs), and only the file the view shows is highlighted.
// - language-nomi-run also has the analyzer's answer for it staged, the JSON
//   nomiSemTokens or nomiSemTokensIn answered for what its editor asks about
//   before the reader edits it (highlight.mjs's semRequest), in
//   nomi/sem/<hash>.json, the hash the first 16 hex digits of the SHA-256 of
//   the source asked about. Its <pre> names the hash (data-nomi-sem), and
//   the editor takes its tokens and frame lines from that file until the
//   reader changes the block (tour-client.mjs's requestSem), so a page that
//   is only read never loads the compiler.
// - Each recorded frame the page shows before a run, a block's hidden
//   frame span and a goal lesson's data-nomi-goal, gets its still list:
//   what the page's own drawing (src/lib/engine) does to draw it, recorded on
//   a 2D context that keeps each call (stillOf), on the element as
//   data-nomi-still, or staged in nomi/still/<hash>.json when it is large.
//   The page draws the frame from it (tour-client.mjs's replayStill), so a
//   page that is only read never loads Nomi.
// - A ```nomi-run block whose program hands the page one sound (marked
//   data-nomi-sound by rehype-shiki.mjs) has that sound staged: the block's
//   program runs here, from the source its editor asks about, and the
//   sound it hands over, { voices, seconds } as run-worker.js's "sound"
//   message carries it, goes on its <pre> as data-nomi-voices, its JSON, or
//   staged in nomi/sound/<hash>.json, the hash of that source, when it is
//   large. The block's player plays it (sound-player.mjs), so a page whose
//   sounds are played as written never loads Nomi.
import { mkdirSync, readFileSync, writeFileSync, readdirSync, statSync } from "node:fs";
import { dirname } from "node:path";
import { createHash, webcrypto } from "node:crypto";
import { gunzipSync } from "node:zlib";
import { fileURLToPath, pathToFileURL } from "node:url";
import { availableParallelism } from "node:os";
import { Worker, isMainThread, parentPort, workerData } from "node:worker_threads";
import { Nomi } from "./src/lib/engine/module.mjs";
import { functionsOf, still as drawStill } from "./src/lib/engine/page.mjs";
import { Parser, Language, Query } from "./public/nomi/web-tree-sitter.js";
import { DEFAULT_STAGE, fileLanguage, fileSections, firstFile, render, renderData, renderFiles, semRequest, stageOf } from "./src/lib/highlight.mjs";

if (!globalThis.crypto) globalThis.crypto = webcrypto;
const asset = (f) => fileURLToPath(new URL(`./public/nomi/${f}`, import.meta.url));

function decode(s) {
  return s
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x([0-9a-fA-F]+);/g, (_, h) => String.fromCodePoint(parseInt(h, 16))) // e.g. Astro's &#x3C; for <
    .replace(/&#(\d+);/g, (_, d) => String.fromCodePoint(parseInt(d, 10)))
    .replace(/&amp;/g, "&"); // last, so &amp;lt; -> &lt; not <
}

// A block's recorded output follows its <code> as a hidden span, which is
// kept as it is. A runnable block of several files is a <pre> in its
// static view (rehype-shiki.mjs), whose <code> holds hidden spans: the
// block's text is the code's text without its tags.
const BLOCK = /<pre([^>]*)><code class="language-(nomi(?:-run|-test)?)"([^>]*)>([\s\S]*?)<\/code>((?:<span hidden[\s\S]*?)?)<\/pre>/g;

// A recorded frame the page shows before a run is the text of a block's
// hidden frame span (rehype-shiki.mjs; tour-client.mjs's frameOf) or a
// goal lesson's solution's data-nomi-goal (lessonOf).
const FRAME = /(<span hidden data-nomi-frame[^>]*)>([^<]*)<\/span>/g;
const GOAL = / data-nomi-goal="([^"]*)"/g;

// The largest still list, in bytes of JSON, the page carries itself. The
// site's largest is about 18 KB, under 1 KB gzipped, smaller than the
// frame's own text beside it.
const STILL_INLINE = 64 * 1024;

// hashOf names what the build stages for source: the first 16 hex digits
// of its SHA-256.
const hashOf = (source) => createHash("sha256").update(source).digest("hex").slice(0, 16);

// The methods of a 2D drawing context that answer nothing, the ones a
// recording can take. A drawing that calls any other, or reads anything
// but its canvas's size, stops the build (recordingContext).
const DRAWS = new Set([
  "save", "restore", "setTransform", "transform", "resetTransform", "translate", "rotate", "scale",
  "clearRect", "fillRect", "strokeRect", "beginPath", "closePath", "moveTo", "lineTo", "bezierCurveTo",
  "quadraticCurveTo", "arc", "arcTo", "ellipse", "rect", "roundRect", "fill", "stroke", "clip",
  "fillText", "strokeText", "setLineDash",
]);

// recordingContext is a 2D drawing context on a canvas width by height
// that draws nothing and keeps what is done to it, in order, as a still
// list: { size: [width, height], names, calls }, names each method called
// and each property set (its name and "="), and calls one array per call
// or set, the index of its name and then its arguments or the value set.
// Reading the canvas's width and height is all a list can answer: any
// other read, or a number JSON cannot hold, throws.
function recordingContext(width, height) {
  const names = [];
  const index = new Map();
  const calls = [];
  const refuse = (what) => {
    throw new Error(`the drawing ${what}, which a recorded still cannot answer`);
  };
  const keep = (name, args) => {
    for (const a of args) if (typeof a === "number" && !Number.isFinite(a)) refuse(`passed ${a} to ${name}`);
    let i = index.get(name);
    if (i === undefined) {
      i = names.length;
      names.push(name);
      index.set(name, i);
    }
    calls.push([i, ...args]);
  };
  const canvas = new Proxy({}, {
    get(_, p) {
      if (p === "width") return width;
      if (p === "height") return height;
      refuse(`read its canvas's ${String(p)}`);
    },
    set(_, p) {
      refuse(`set its canvas's ${String(p)}`);
    },
  });
  const ctx = new Proxy({}, {
    get(_, p) {
      if (p === "canvas") return canvas;
      if (DRAWS.has(p)) return (...args) => keep(p, args);
      refuse(`read ${String(p)} from its context`);
    },
    set(_, p, value) {
      keep(`${String(p)}=`, [value]);
      return true;
    },
  });
  return { ctx, list: () => ({ size: [width, height], names, calls }) };
}

// stillOf is what the page does to draw frame, a recorded frame's text, on a
// canvas of the frame's stage at one pixel to a unit (recordingContext), or
// null for a text that is no frame. The page draws it (tour-client.mjs's
// replayStill) at its canvas's size.
function stillOf(frame) {
  const [width, height] = stageOf(frame) ?? DEFAULT_STAGE;
  const { ctx, list } = recordingContext(width, height);
  return drawStill(ctx, frame) ? null : list();
}

// prehighlighter loads the module (the staged nomi-web.wasm.gz) and the
// grammar, and answers processHtml(html, stage): html with its Nomi blocks
// highlighted and each recorded frame's still list beside it (still), and
// what it stages handed to stage(path, contents), path under nomi/: each
// ```nomi-run block's analyzer answer (sem/<hash>.json), and each still list
// and sound too large for the page (still/<hash>.json, sound/<hash>.json).
export async function prehighlighter() {
  const nomi = functionsOf(await Nomi.load(gunzipSync(readFileSync(asset("nomi-web.wasm.gz")))));

  // Syntax (tree-sitter grammar + queries).
  await Parser.init({ locateFile: () => asset("web-tree-sitter.wasm") });
  const lang = await Language.load(new Uint8Array(readFileSync(asset("tree-sitter-nomi.wasm"))));
  const parser = new Parser();
  parser.setLanguage(lang);
  const query = new Query(lang, readFileSync(asset("highlights.scm"), "utf8"));

  // highlight renders a block, and answers its HTML and the analyzer's
  // answer for what its editor asks about (semRequest), the JSON the wasm
  // answered. A multi-file one is rendered a file at a time, each in its
  // own language as its editor tab shows it (renderFiles): a Nomi file with
  // the semantic tokens the editor gets for its tab, from the analysis of
  // the whole block; a nomi.toml or JSON file in its colors. A runnable
  // block of several files shows only the file its editor opens on
  // (firstFile), as rehype-shiki.mjs's staticView laid it out; a static
  // block shows every file. A ```nomi-run frame block (framed) has its
  // frame lines muted, as its editor mutes them.
  // Each answer below is a function of its text alone, and the book shows
  // one program many times (a chapter's first program is the last
  // chapter's final one, and each step's program is kept for its Reset),
  // so each is asked of the wasm once a build and remembered (once).
  const once = (memo, key, make) => {
    if (!memo.has(key)) memo.set(key, make());
    return memo.get(key);
  };
  // spent is the milliseconds each kind of answer took, for the build's
  // last line: a build that grows slow says where.
  const spent = { highlight: 0, still: 0, sound: 0 };
  const timed = (kind, make) => {
    const from = performance.now();
    try {
      return make();
    } finally {
      spent[kind] += performance.now() - from;
    }
  };
  const highlights = new Map();
  const highlight = (code, runnable, framed) =>
    once(highlights, `${runnable ? 1 : 0}${framed ? 1 : 0}${code}`, () => timed("highlight", () => highlightNow(code, runnable, framed)));
  const highlightNow = (code, runnable, framed) => {
    const { source, files } = semRequest(code);
    const answer = (files ? nomi.nomiSemTokensIn(source, ...files) : nomi.nomiSemTokens(source)) || "{}";
    const sem = JSON.parse(answer);
    if (!files) {
      const captures = query.captures(parser.parse(code).rootNode);
      return { html: render(captures, sem.tokens ?? [], code, framed ? { frameLines: sem.frame ?? [] } : {}), source, answer };
    }
    const sections = fileSections(code);
    const frame = sem.frame ?? {};
    const shown = runnable ? firstFile(sections.files) : -1;
    const html = renderFiles(sections, (name, lang, text) => {
      if (lang !== "nomi") return renderData(lang, text);
      const options = framed ? { frameLines: frame[name] ?? [] } : {};
      return render(query.captures(parser.parse(text).rootNode), sem.tokens?.[name] ?? [], text, options);
    }, shown);
    return { html, source, answer };
  };

  // still answers the attribute that carries frame's still list
  // (stillOf), data-nomi-still, or "" for a text that is no frame.
  // A list of up to STILL_INLINE bytes of JSON is the attribute's value;
  // a larger one is staged as still/<hash>.json, the hash of the frame's
  // text, and the attribute names the hash.
  const stills = { inline: 0, staged: 0, none: 0, bytes: 0, largest: 0 };
  const still = (frame, stage) => {
    const list = timed("still", () => stillOf(frame));
    if (!list) {
      stills.none++;
      return "";
    }
    const json = JSON.stringify(list);
    stills.largest = Math.max(stills.largest, json.length);
    if (json.length > STILL_INLINE) {
      const hash = hashOf(frame);
      stage(`still/${hash}.json`, json);
      stills.staged++;
      return ` data-nomi-still="${hash}"`;
    }
    stills.inline++;
    stills.bytes += json.length;
    return ` data-nomi-still="${json.replace(/&/g, "&amp;").replace(/"/g, "&quot;")}"`;
  };

  // voices answers the attribute that carries the sound source's program
  // hands over, data-nomi-voices: its JSON, { voices, seconds }, up to
  // STILL_INLINE bytes, or for a larger one the hash of source, its JSON
  // staged as sound/<hash>.json. A program that fails stops the build.
  const sounds = { inline: 0, staged: 0, bytes: 0 };
  const voices = (source, stage) => {
    const played = timed("sound", () => nomi.nomiSoundOf(source));
    if (played.error) throw new Error(`a sound block's program failed: ${played.error}\n${source}`);
    const json = JSON.stringify(played.sound);
    if (json.length > STILL_INLINE) {
      const hash = hashOf(source);
      stage(`sound/${hash}.json`, json);
      sounds.staged++;
      return ` data-nomi-voices="${hash}"`;
    }
    sounds.inline++;
    sounds.bytes += json.length;
    return ` data-nomi-voices="${json.replace(/&/g, "&amp;").replace(/"/g, "&quot;")}"`;
  };

  const processHtml = (html, stage) => {
    const highlighted = html.replace(BLOCK, (_m, preAttrs, lang, codeAttrs, body, hidden) => {
      const framed = /\bdata-nomi-framed="1"/.test(preAttrs);
      const plays = /\bdata-nomi-sound="/.test(preAttrs);
      const { html: hl, source, answer } = highlight(decode(body.replace(/<[^>]*>/g, "")).replace(/\n+$/, ""), lang !== "nomi", framed);
      if (lang === "nomi") {
        return `<div class="nomi-chip nomi-chip-nomi"><pre class="nomi-tour nomi-code-nomi">${hl}</pre></div>`;
      }
      let stamp = "";
      if (lang === "nomi-run") {
        const hash = hashOf(source);
        stage(`sem/${hash}.json`, answer);
        stamp = ` data-nomi-sem="${hash}"`;
        // A block sounds the source its editor asks about.
        if (plays) stamp += voices(source, stage);
      }
      return `<pre${preAttrs}${stamp}><code class="language-${lang}"${codeAttrs}>${hl}</code>${hidden}</pre>`;
    });
    return highlighted
      .replace(/<pre class="nomi-tour"([^>]*)><span class="line">/g, '<pre class="nomi-tour nomi-code-go"$1><span class="line">')
      .replace(FRAME, (_m, open, text) => `${open}${still(decode(text), stage)}>${text}</span>`)
      .replace(GOAL, (m, text) => m + still(decode(text), stage));
  };
  processHtml.stills = stills;
  processHtml.sounds = sounds;
  processHtml.spent = spent;
  return processHtml;
}

// The build runs the pages on several threads, each with a module of its
// own: a worker (below) takes one page at a time from the main thread,
// highlights it and stages what it needs, and at the end hands back what
// it counted. WORKERS is how many, the machine's cores up to 6, since
// each holds the compiler's heap; NOMI_PREHIGHLIGHT_WORKERS sets it.
const WORKERS = Math.max(1, Number(process.env.NOMI_PREHIGHLIGHT_WORKERS) || Math.min(availableParallelism(), 6));

if (!isMainThread && workerData?.prehighlight) {
  const { distDir } = workerData;
  const processHtml = await prehighlighter();
  // staged is each file this worker staged, by its path, with its size.
  const staged = {};
  const stage = (path, contents) => {
    const file = `${distDir}/nomi/${path}`;
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, contents);
    staged[path] = contents.length;
  };
  const pages = [];
  let blocks = 0;
  parentPort.on("message", (page) => {
    if (page === null) {
      const { stills, sounds, spent } = processHtml;
      parentPort.postMessage({ done: { staged, pages, blocks, stills, sounds, spent } });
      process.exit(0);
    }
    const html = readFileSync(page, "utf8");
    const from = Date.now();
    const out = processHtml(html, (path, contents) => {
      if (path.startsWith("sem/")) blocks++;
      stage(path, contents);
    });
    pages.push([Date.now() - from, page.slice(distDir.length)]);
    if (out !== html) writeFileSync(page, out);
    parentPort.postMessage({ next: true });
  });
  parentPort.postMessage({ next: true });
} else if (isMainThread && process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const started = Date.now();
  const distDir = fileURLToPath(new URL(process.argv[2] || "dist", import.meta.url));
  const found = [];
  const walk = (dir) => {
    for (const e of readdirSync(dir)) {
      const p = `${dir}/${e}`;
      const stat = statSync(p);
      if (stat.isDirectory()) walk(p);
      else if (p.endsWith(".html")) found.push([stat.size, p]);
    }
  };
  walk(distDir);
  // The largest pages go out first, so no thread is left with one of them
  // while the others have finished.
  const queue = found.sort((a, b) => b[0] - a[0]).map(([, p]) => p);
  const results = await Promise.all(
    Array.from({ length: Math.min(WORKERS, queue.length || 1) }, () => new Promise((resolve, reject) => {
      const worker = new Worker(new URL(import.meta.url), { workerData: { prehighlight: true, distDir } });
      let done = null;
      worker.on("message", (m) => {
        if (m.done) done = m.done;
        else worker.postMessage(queue.length ? queue.shift() : null);
      });
      worker.on("error", reject);
      worker.on("exit", (code) => (done ? resolve(done) : reject(new Error(`a prehighlight thread stopped with status ${code} before it finished`))));
    })),
  );
  // A program two threads met was staged by each, to the same file, so the
  // files are counted by their paths.
  const files = Object.assign({}, ...results.map((r) => r.staged));
  const count = (kind) => Object.keys(files).filter((path) => path.startsWith(`${kind}/`));
  const sum = (pick) => results.reduce((n, r) => n + pick(r), 0);
  const most = (pick) => results.reduce((n, r) => Math.max(n, pick(r)), 0);
  const pages = results.flatMap((r) => r.pages);
  const secs = (ms) => `${(ms / 1000).toFixed(1)} s`;
  const kb = (n) => `${Math.round(n / 1024)} KB`;
  console.log(
    `prehighlight: done in ${((Date.now() - started) / 1000).toFixed(1)} s on ${results.length} threads, ${sum((r) => r.blocks)} analyzer answers staged in ${distDir}/nomi; ` +
      `${sum((r) => r.stills.inline)} still lists in their pages (${kb(sum((r) => r.stills.bytes))}, the largest ${kb(most((r) => r.stills.largest))}), ` +
      `${sum((r) => r.stills.staged)} staged, ${sum((r) => r.stills.none)} frames with none; ` +
      `${sum((r) => r.sounds.inline)} sounds in their pages (${sum((r) => r.sounds.bytes)} bytes), ${sum((r) => r.sounds.staged)} staged`,
  );
  console.log(
    `prehighlight: across the threads, highlighting ${secs(sum((r) => r.spent.highlight))}, ` +
      `stills ${secs(sum((r) => r.spent.still))}, sounds ${secs(sum((r) => r.spent.sound))}; slowest pages: ` +
      pages.sort((a, b) => b[0] - a[0]).slice(0, 5).map(([ms, page]) => `${page} ${secs(ms)}`).join(", "),
  );
  process.exit(0);
}
