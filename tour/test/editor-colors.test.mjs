// An editor keeps what only the analyzer tells it (here, that a call has
// effects, which the page draws bold) while the reader types: right after a key, before the analyzer has answered for the
// new text, and after it has. Every kind of block is held to that, since
// each gets its tokens by its own path: a plain block's edit runs it, and a
// manual block, one that draws and one its lesson checks ask for the tokens
// alone.
//
// The test loads tour-client.mjs into headless Chrome with a fake run
// worker, which answers a source's tokens as the analyzer would for these
// sources: `io` a namespace, `main` a function and `println` a function
// with effects. The grammar's captures color names too, so the test reads
// the effect class, which no capture gives. It needs
// the staged assets in public/nomi/ (scripts/build-tour-wasm.sh) and Chrome
// (NOMI_CHROME names its binary), and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TOUR, built, fence, findChrome, openPage, serve } from "./chrome.mjs";

const SOURCE = 'import std::io\n\nfn main()\n    io.println("hi")\nend';
const LESSON = `${SOURCE}\n\ntest "it runs"\n    assert True\nend`;
const FILES = `// FILE: main.nomi\n${SOURCE}\n\n// FILE: nomi.toml\n[package]\nname = "hi"`;
const STILL = "first frame:\nStage{width: 400, height: 300}\nCircle{radius: 10.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}";
const MOVING = `${STILL}\nlater frame:\nStage{width: 400, height: 300}\nCircle{radius: 20.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}`;

// The blocks, in page order, by the name a failure gives.
const BLOCKS = [
  ["plain", fence("nomi-run", "", SOURCE, "hi")],
  ["frame", fence("nomi-run", "frame", SOURCE, "hi")],
  ["manual", fence("nomi-run", "manual", SOURCE, "hi")],
  ["predict", fence("nomi-run", "predict", SOURCE, "hi")],
  ["draws", fence("nomi-run", "", SOURCE, STILL)],
  ["animates", fence("nomi-run", "", SOURCE, MOVING)],
  ["several files", fence("nomi-run", "", FILES, "hi")],
  ["lesson", [...fence("nomi-run", "lesson", LESSON), ...fence("nomi-solution", "", LESSON)]],
];

const page = async () => `<!doctype html>
<html><head><meta charset="utf-8">
<script>
window.posted = [];
const tokensOf = (text) =>
  text.split("\\n").flatMap((l, i) =>
    [...l.matchAll(/\\b(io|main|println)\\b/g)]
      .filter((m) => !l.startsWith("import"))
      .map((m) => ({ line: i + 1, col: m.index + 1, len: m[0].length, type: m[0] === "io" ? "namespace" : "function", effect: m[0] === "println" })));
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
    ? { semtokens: Object.fromEntries(m.files.map((f) => [f, tokensOf(filesOf(m.source)[f] ?? "")])) }
    : { semtokens: tokensOf(m.source) };
window.Worker = class {
  postMessage(m) {
    window.posted.push(m);
    setTimeout(() => {
      const send = (data) => this.onmessage && this.onmessage({ data });
      if (m.op === "sem") send({ id: m.id, op: "sem", ...answer(m) });
      else if (m.op === "format") send({ id: m.id, op: "format", output: m.source, error: "" });
      else if (m.op === "hover") send({ id: m.id, op: "hover", markdown: "" });
      else if (!m.op) {
        send({ id: m.id, kind: "start" });
        send({ id: m.id, kind: "sem", ...answer(m) });
        send({ id: m.id, kind: "run", output: "hi\\n", error: "", stage: "" });
      }
    }, 0);
  }
  terminate() {}
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
${(await Promise.all(BLOCKS.map(([, nodes]) => built(nodes)))).join("\n")}
</body></html>`;

// colors answers what only the analyzer colored in an editor's highlight
// layer: the text of each span marked as having effects.
const IN_PAGE = `
const waitFor = async (what, ok) => {
  for (let i = 0; i < 300; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + (typeof what === "function" ? what() : what));
};
const widgets = () => [...document.querySelectorAll(".nomi-interactive")];
const layer = (w) => w.querySelector(".nomi-editor:not([hidden]) .nomi-hl") || w.querySelector(".nomi-hl");
const area = (w) => w.querySelector(".nomi-editor:not([hidden]) textarea") || w.querySelector("textarea");
const colors = (w) =>
  [...layer(w).querySelectorAll(".tok-effect")].map((s) => s.textContent);
`;

test("every kind of editor keeps the analyzer's colors through an edit", async (t) => {
  const chrome = findChrome();
  if (!chrome) return t.skip("no Chrome; NOMI_CHROME names its binary");
  if (!existsSync(join(TOUR, "public/nomi/web-tree-sitter.js"))) {
    return t.skip("public/nomi/ is not staged; run scripts/build-tour-wasm.sh");
  }
  const server = await serve(await page());
  const profile = mkdtempSync(join(tmpdir(), "nomi-tour-chrome-"));
  let tab = null;
  try {
    tab = await openPage(chrome, `http://127.0.0.1:${server.address().port}/`, profile);
    const seen = await tab.evaluate(`(async () => {${IN_PAGE}
      const want = ["println"];
      await waitFor("the ${BLOCKS.length} editors", () => widgets().length === ${BLOCKS.length});
      const out = [];
      for (const [i, w] of widgets().entries()) {
        const name = ${JSON.stringify(BLOCKS.map(([n]) => n))}[i];
        // A predict block's editor is read-only until the reader looks.
        [...w.querySelectorAll("button")].find((b) => b.textContent.trim() === "Show me")?.click();
        await waitFor(() => name + ": the first answer, with " + JSON.stringify(colors(w)), () => colors(w).join() === want.join());
        const before = colors(w);
        // A blank line typed after main's first line touches no name.
        const ta = area(w);
        const at = ta.value.indexOf("fn main()") + "fn main()".length;
        const asked = window.posted.length;
        ta.setRangeText("\\n", at, at, "end");
        ta.dispatchEvent(new Event("input"));
        const typed = colors(w);
        await waitFor(name + ": the edit's answer", () => window.posted.slice(asked).some((m) => m.op === "sem" || !m.op));
        await new Promise((r) => setTimeout(r, 150));
        out.push({ before, typed, answered: colors(w) });
      }
      return out;
    })()`);
    const want = ["println"];
    for (const [i, [name]] of BLOCKS.entries()) {
      assert.deepEqual(seen[i].before, want, `${name}: the analyzer's colors once it has answered`);
      assert.deepEqual(seen[i].typed, want, `${name}: right after a key, before the analyzer answers for the new text`);
      assert.deepEqual(seen[i].answered, want, `${name}: after the analyzer answers for the new text`);
    }
  } finally {
    await tab?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
