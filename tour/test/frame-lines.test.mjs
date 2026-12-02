// A ```nomi-run frame block mutes its frame, the lines every program has:
// its imports, the line that opens `fn main` and main's `end`. The wasm
// answers the lines with the tokens (cmd/nomi-wasm, highlight.FrameLines);
// the page gives each character of them the class nomi-frame.
//
// The first tests hold highlight.mjs's render and rehype-shiki.mjs to that.
// The last loads tour-client.mjs into headless Chrome with a fake run worker
// that answers each source's frame as the wasm would for these sources. It
// needs the staged assets in public/nomi/ (scripts/build-tour-wasm.sh) and
// Chrome (NOMI_CHROME names its binary), and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { render } from "../src/lib/highlight.mjs";
import rehypeShiki from "../src/lib/rehype-shiki.mjs";
import { TOUR, findChrome, openPage, serve } from "./chrome.mjs";

test("render gives each character of a frame line, and no line break, the class nomi-frame", () => {
  const code = "import play\n\nfn main()\n    play.show()\nend";
  const html = render([], [{ line: 3, col: 4, len: 4, type: "function" }], code, { frameLines: [1, 3, 5] });
  assert.equal(
    html,
    '<span class="nomi-frame">import play</span>\n\n<span class="nomi-frame">fn </span><span class="tok-fn nomi-frame">main</span><span class="nomi-frame">()</span>\n    play.show()\n<span class="nomi-frame">end</span>',
  );
  assert.equal(render([], [], code), code, "with no frame lines nothing is muted");
});

test("the build marks a frame block, and the solution of a frame lesson", async () => {
  const fence = (lang, meta) => ({
    type: "element",
    tagName: "pre",
    properties: {},
    children: [{ type: "element", tagName: "code", properties: { className: [lang] }, data: { meta }, children: [{ type: "text", value: "fn main()\nend\n" }] }],
  });
  const tree = {
    type: "root",
    children: [
      fence("language-nomi-run", "lesson frame"),
      fence("language-nomi-solution", ""),
      fence("language-nomi-run", "lesson"),
      fence("language-nomi-solution", ""),
      fence("language-nomi-run", "predict"),
    ],
  };
  await rehypeShiki()(tree);
  const [lesson, framedSolution, plainLesson, plainSolution, predict] = tree.children;
  assert.equal(lesson.properties.dataNomiFramed, "1");
  assert.equal(framedSolution.children[0].properties.dataNomiFramed, "1", "a frame lesson's solution is muted as its lesson is");
  assert.equal(plainLesson.properties.dataNomiFramed, undefined);
  assert.equal(plainSolution.children[0].properties.dataNomiFramed, undefined);
  assert.equal(predict.properties.dataNomiFramed, undefined);
});

// The page: a frame block of one file, a frame block of two (its nomi.toml
// is no Nomi tab), and a block of one file with no frame word, each with a
// record, so each asks for its tokens on load. The fake worker answers a
// source's frame as cmd/nomi-wasm does for these sources (its import
// lines, `fn main` and the `end` at column 1), and null for one holding
// `(((`, which does not parse. While window.holdRuns is set it holds each
// run until window.finishHeld().
const SOURCE = 'import std::io\n\nfn main()\n    io.println("hi")\nend';
const PAGE = `<!doctype html>
<html><head><meta charset="utf-8">
<script>
window.posted = [];
window.holdRuns = false;
window.held = [];
window.finishHeld = () => {
  for (const h of window.held.splice(0)) h();
};
const frameOf = (text) =>
  text.includes("(((") ? null : text.split("\\n").flatMap((l, i) => (/^(import\\b|fn main\\b|end$)/.test(l) ? [i + 1] : []));
const filesOf = (source) => {
  const files = {};
  let name = null;
  for (const line of source.split("\\n")) {
    const m = /^\\/\\/ FILE: (\\S+)$/.exec(line);
    if (m) files[(name = m[1])] = [];
    else if (name) files[name].push(line);
  }
  for (const k in files) files[k] = files[k].join("\\n").replace(/^\\n+/, "").replace(/\\n+$/, "");
  return files;
};
const answer = (m) =>
  m.files
    ? { semtokens: {}, frame: Object.fromEntries(m.files.map((f) => [f, frameOf(filesOf(m.source)[f] ?? "")])) }
    : { semtokens: [], frame: frameOf(m.source) };
window.Worker = class {
  postMessage(m) {
    window.posted.push(m);
    setTimeout(() => {
      const send = (data) => this.onmessage && this.onmessage({ data });
      if (m.op === "sem") send({ id: m.id, op: "sem", ...answer(m) });
      else if (m.op === "format") send({ id: m.id, op: "format", output: m.source, error: "" });
      else if (m.op === "hover") send({ id: m.id, op: "hover", markdown: "" });
      else if (!m.op) {
        const finish = () => {
          send({ id: m.id, kind: "sem", ...answer(m) });
          send({ id: m.id, kind: "run", output: "ran\\n", error: "" });
        };
        send({ id: m.id, kind: "start" });
        if (window.holdRuns) window.held.push(finish);
        else finish();
      }
    }, 0);
  }
  terminate() {}
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
<pre class="nomi-tour" data-nomi-framed="1"><code class="language-nomi-run">${SOURCE}
</code><span hidden data-nomi-recorded>hi</span></pre>
<pre class="nomi-tour" data-nomi-framed="1"><code class="language-nomi-run">// FILE: main.nomi
${SOURCE}

// FILE: nomi.toml
[package]
name = "hi"
</code><span hidden data-nomi-recorded>hi</span></pre>
<pre class="nomi-tour"><code class="language-nomi-run">${SOURCE}
</code><span hidden data-nomi-recorded>hi</span></pre>
</body></html>`;

// Helpers each evaluation defines in the page. muted answers the 1-based
// lines of an editor's highlight layer that hold a muted character.
const IN_PAGE = `
const waitFor = async (what, ok) => {
  for (let i = 0; i < 300; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what + ": " + JSON.stringify(window.posted));
};
const widgets = () => [...document.querySelectorAll(".nomi-interactive")];
const muted = (hl) => {
  const lines = new Set();
  let line = 1;
  const walk = (node, inFrame) => {
    for (const c of node.childNodes) {
      if (c.nodeType === 3) {
        for (const ch of c.data) {
          if (ch === "\\n") line++;
          else if (inFrame) lines.add(line);
        }
      } else walk(c, inFrame || c.classList.contains("nomi-frame"));
    }
  };
  walk(hl, false);
  return [...lines];
};
const layer = (w) => w.querySelector(".nomi-editor:not([hidden]) .nomi-hl");
const edit = (w, text, caret = text.length) => {
  const ta = w.querySelector(".nomi-editor:not([hidden]) textarea");
  ta.value = text;
  ta.setSelectionRange(caret, caret);
  ta.dispatchEvent(new Event("input"));
};
`;

test("a frame block mutes its frame as the reader edits it, and a block without the word mutes nothing", async (t) => {
  const chrome = findChrome();
  if (!chrome) return t.skip("no Chrome; NOMI_CHROME names its binary");
  if (!existsSync(join(TOUR, "public/nomi/web-tree-sitter.js"))) {
    return t.skip("public/nomi/ is not staged; run scripts/build-tour-wasm.sh");
  }
  const server = await serve(PAGE);
  const profile = mkdtempSync(join(tmpdir(), "nomi-tour-chrome-"));
  let page = null;
  try {
    page = await openPage(chrome, `http://127.0.0.1:${server.address().port}/`, profile);
    const loaded = await page.evaluate(`(async () => {${IN_PAGE}
      await waitFor("the three blocks' tokens", () =>
        widgets().length === 3 && window.posted.filter((m) => m.op === "sem").length === 3);
      await waitFor("the frame", () => muted(layer(widgets()[1])).length > 0);
      return widgets().map((w) => muted(layer(w)));
    })()`);
    assert.deepEqual(loaded, [[1, 3, 5], [1, 3, 5], []], "the frame blocks mute their imports, main's first line and its end; the other block mutes nothing");

    const grown = 'import std::io\n\nfn main()\n    io.println("hi")\n    io.println("there")\nend';
    const edited = await page.evaluate(`(async () => {${IN_PAGE}
      window.holdRuns = true;
      const w = widgets()[0];
      const grown = ${JSON.stringify(grown)};
      edit(w, grown);
      const before = muted(layer(w));
      await waitFor("the held run", () => window.held.length === 1);
      window.finishHeld();
      await waitFor("the run's frame", () => window.posted.filter((m) => !m.op).length === 1);
      await new Promise((r) => setTimeout(r, 100));
      const answered = muted(layer(w));

      // Code that does not parse keeps the frame the last answer gave.
      const broken = grown.replace('("there")', '((("there"');
      edit(w, broken, broken.indexOf("(((") + 3);
      await waitFor("the held run", () => window.held.length === 1);
      window.finishHeld();
      await waitFor("the broken run's frame", () => window.posted.filter((m) => !m.op).length === 2);
      await new Promise((r) => setTimeout(r, 100));
      const kept = muted(layer(w));

      // The line the cursor is on is not muted.
      const ta = w.querySelector("textarea");
      ta.focus();
      ta.setSelectionRange(2, 2);
      ta.dispatchEvent(new Event("keyup"));
      const onImport = muted(layer(w));
      ta.blur();
      return { before, answered, kept, onImport, after: muted(layer(w)) };
    })()`);
    assert.deepEqual(edited, {
      before: [1, 3, 6],
      answered: [1, 3, 6],
      kept: [1, 3, 6],
      onImport: [3, 6],
      after: [1, 3, 6],
    }, "a line added inside main keeps the frame on the right lines, before the answer and after it, and so does code that does not parse");

    const tabs = await page.evaluate(`(async () => {${IN_PAGE}
      window.holdRuns = false;
      const w = widgets()[1];
      edit(w, ${JSON.stringify("import std::io\n\nfn main()\n    x = 1\n    dbg x\n" + 'end')});
      await waitFor("the tab's frame", () => window.posted.filter((m) => !m.op).length === 3 && muted(layer(w)).includes(6));
      return muted(layer(w));
    })()`);
    assert.deepEqual(tabs, [1, 3, 6], "a multi-file block's Nomi tab follows its edits too");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
