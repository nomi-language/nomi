// A ```nomi-run preview block shows what a chapter will build: its picture,
// and none of its code. The build writes it as the output panel of a block
// that draws (rehype-shiki.mjs's staticView), its picture with its grid
// and, for an animation, its time control, then its recorded output, with
// no file names, bar or editor; the block's text stays in a hidden <pre>,
// which the page runs and never shows. The first test holds the build's
// HTML to that, for a block of one file and one of several. The second
// loads tour-client.mjs into headless Chrome with a run worker faked to
// record each message: the block becomes its picture alone, with no
// editor or controls, its recorded frame is drawn, and Play hands the
// hidden program to the worker as a drawing run. It needs the staged
// assets in public/nomi/ (scripts/build-tour-wasm.sh) and Chrome
// (NOMI_CHROME names its binary), and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { toHtml } from "hast-util-to-html";
import rehypeShiki from "../src/lib/rehype-shiki.mjs";
import { TOUR, fence, findChrome, openPage, serve } from "./chrome.mjs";

const program = `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) - 100, 0))\nend`;
const toml = '[package]\nname = "preview"\nentry_points = ["main"]';
const twoFiles = `// FILE: main.nomi\n${program}\n\n// FILE: nomi.toml\n${toml}`;
// The frame of the circle at x.
const at = (x) => `Save\nMove{x: ${x}.0, y: 0.0}\nCircle{radius: 10.0, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}\nRestore`;
const record = `moving\nfirst frame:\nStage{width: 400, height: 300}\n${at(-100)}\nlater frame:\nStage{width: 400, height: 300}\n${at(-70)}`;

// shown is the text of a built tree a reader sees: the text of every node
// that no hidden element holds.
function shown(node) {
  if (node.type === "text") return node.value;
  if (node.properties?.hidden) return "";
  return (node.children ?? []).map(shown).join("");
}

async function build(nodes) {
  const tree = { type: "root", children: nodes };
  await rehypeShiki()(tree);
  return { tree, html: toHtml(tree) };
}

test("a preview block is built as its picture and output, its code hidden", async () => {
  for (const [name, source] of [["one file", program], ["several files", twoFiles]]) {
    const { tree, html } = await build(fence("nomi-run", "preview", source, record));
    assert.match(html, /^<div data-nomi-preview="1" data-nomi-draws="1" data-nomi-animates="1" class="nomi-interactive nomi-preview is-static">/, `${name}: the view`);
    assert.match(
      html,
      /<div class="nomi-stage"><div class="nomi-out-head" data-pagefind-ignore=""><span class="nomi-out-title">Picture<\/span><span class="nomi-grid-button">Grid<\/span><span class="nomi-stage-where"><\/span><\/div><div class="nomi-stage-canvas" style="--stage-width:400;--stage-height:300"><\/div><div class="nomi-stage-grid" [^>]*>(<span class="nomi-grid-[xy][^"]*" style="[^"]*">-?\d+<\/span>){6}<\/div><div class="nomi-stage-control" [^>]*><span class="nomi-hold-button is-held">Play<\/span>/,
      `${name}: the picture, its grid and its time control`,
    );
    assert.match(html, /<pre class="nomi-out"><span data-nomi-recorded="">moving<\/span><\/pre>/, `${name}: the recorded output`);
    assert.match(html, /<span hidden data-nomi-frame="" data-pagefind-ignore="">Stage/, `${name}: the frame the page draws`);
    assert.doesNotMatch(html, /nomi-main|nomi-bar|nomi-editor|nomi-tab|nomi-tree|nomi-path|<textarea/, `${name}: no editor, bar or file names`);

    // The program is in the page for the worker, hidden, and nowhere else.
    assert.match(html, /<pre hidden data-pagefind-ignore=""><code class="language-nomi-run">/, `${name}: the hidden program`);
    const text = shown(tree);
    assert.ok(text.includes("moving"), `${name}: the output shows`);
    for (const line of source.split("\n").filter((l) => l.trim().length > 3)) {
      assert.ok(!text.includes(line.trim()), `${name}: the page shows the program's line ${JSON.stringify(line)}`);
    }
  }
});

const PAGE = `<!doctype html>
<html><head><meta charset="utf-8">
<script>
window.posted = [];
window.Worker = class {
  postMessage(m) {
    window.posted.push(m.op === "draw" ? { ...m, pictures: m.pictures.map((p) => ({ ...p, canvas: undefined })) } : { ...m, canvas: undefined });
    setTimeout(() => {
      const send = (data) => this.onmessage && this.onmessage({ data });
      if (m.op === "sem") send({ id: m.id, op: "sem", semtokens: [] });
      else if (m.op === "draw") {
        for (const p of m.pictures) {
          send({ id: p.id, kind: "start" });
          send({ id: p.id, kind: "frame", tick: 0 });
        }
      }
    }, 0);
  }
  terminate() {}
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
${(await build(fence("nomi-run", "preview", twoFiles, record))).html}
</body></html>`;

test("a preview block is its picture alone, and Play runs its hidden program", async (t) => {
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
    const opened = await page.evaluate(`(async () => {
      const ready = () => document.querySelector(".nomi-preview:not(.is-static)") && window.posted.some((m) => m.op === "still");
      for (let i = 0; !ready(); i++) {
        if (i === 300) throw new Error("the preview did not open: " + JSON.stringify(window.posted));
        await new Promise((r) => setTimeout(r, 50));
      }
      const w = document.querySelector(".nomi-preview");
      return {
        static: document.querySelectorAll(".is-static").length,
        parts: [...w.children].map((c) => c.className),
        editors: w.querySelectorAll("textarea, .nomi-main, .nomi-bar, .nomi-live-controls, .nomi-copy, button.nomi-run-button").length,
        title: w.querySelector(".nomi-stage .nomi-out-title").textContent,
        button: w.querySelector(".nomi-stage-control button")?.textContent ?? null,
        stills: window.posted.filter((m) => m.op === "still").map((m) => m.frame),
        text: document.body.innerText,
      };
    })()`);
    assert.equal(opened.static, 0, "the static view is replaced");
    assert.deepEqual(opened.parts, ["nomi-out-panel"], "the block is its output panel alone");
    assert.equal(opened.editors, 0, "no editor, bar or controls");
    assert.equal(opened.title, "Picture");
    assert.equal(opened.button, "Play");
    assert.deepEqual(opened.stills, [`Stage{width: 400, height: 300}\n${at(-100)}`], "the recorded frame is drawn");
    for (const line of twoFiles.split("\n").filter((l) => l.trim().length > 3)) {
      assert.ok(!opened.text.includes(line.trim()), `the page shows the program's line ${JSON.stringify(line)}`);
    }

    const draws = await page.evaluate(`(async () => {
      document.querySelector(".nomi-preview .nomi-stage-control button").click();
      for (let i = 0; !window.posted.some((m) => m.op === "draw"); i++) {
        if (i === 300) throw new Error("Play sent no drawing run: " + JSON.stringify(window.posted));
        await new Promise((r) => setTimeout(r, 50));
      }
      return window.posted.filter((m) => m.op === "draw").map((m) => m.pictures.map((p) => ({ source: p.source, files: p.files })));
    })()`);
    assert.deepEqual(draws, [[{ source: twoFiles, files: ["main.nomi"] }]], "Play runs the hidden program on the picture");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
