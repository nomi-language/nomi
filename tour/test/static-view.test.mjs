// A ```nomi-run block of several files arrives in the page as its editor's
// first view (rehype-shiki.mjs's staticView): the files' tabs with the open
// one marked, that file alone, and the output panel with the block's
// picture (with its grid and its Grid button, pressed), an animation's
// time control and the recorded output, while its
// <code> still holds the block's
// whole text for the editor. The first test holds the build's HTML to that.
// The second loads the page into headless Chrome with the site's
// stylesheet, measures each block and where the text after it starts,
// then runs tour-client.mjs (with a fake run worker) and measures them
// again once every block is an editor: the page below a block moves by no
// more than a few pixels. It needs the staged assets in public/nomi/
// (scripts/build-tour-wasm.sh) and Chrome (NOMI_CHROME names its binary),
// and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileSections, firstFile, renderFiles } from "../src/lib/highlight.mjs";
import { TOUR, built as build, fence, findChrome, openPage, serve } from "./chrome.mjs";

const toml = '[package]\nname = "picture"\nentry_points = ["main"]\n\n[dependencies]\nplay = { dir = "tour_packages/play" }';
const program = (body) => `import play\n\nfn main()\n    ${body} |> play.show()\nend`;
const twoFiles = (body) => `// FILE: main.nomi\n${program(body)}\n\n// FILE: nomi.toml\n${toml}`;
const circle = (r) => `Circle{radius: ${r}.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}`;
const frame = (r) => `first frame:\nStage{width: 400, height: 300}\n${circle(r)}`;

const paragraph = (s) => ({ type: "element", tagName: "p", properties: { className: ["after"] }, children: [{ type: "text", value: s }] });

// What a reader sees of an element's HTML: its text without what is hidden.
const visible = (html) =>
  html
    .replace(/<span hidden(?:="")?>[\s\S]*?<\/span>/g, "")
    .replace(/<[^>]+>/g, "")
    .replace(/&#x3C;/g, "<")
    .replace(/&lt;/g, "<")
    .replace(/&amp;/g, "&");
const codeText = (html) =>
  /<code class="language-nomi-run">([\s\S]*?)<\/code>/.exec(html)[1].replace(/<[^>]+>/g, "").replace(/&#x3C;/g, "<").replace(/&lt;/g, "<").replace(/&amp;/g, "&");

test("a block of several files is built as its editor's first view", async () => {
  const source = twoFiles("play.circle(60)");
  const html = await build(fence("nomi-run", "", source, "printed"));
  const shown = visible(html);
  assert.match(html, /^<div class="nomi-interactive nomi-multifile is-static">/);
  assert.match(html, /<span class="nomi-tab is-active">main\.nomi<\/span>/);
  assert.match(html, /<span class="nomi-tab">nomi\.toml<\/span>/);
  assert.ok(shown.includes(program("play.circle(60)")), "the open file shows");
  assert.ok(!shown.includes("// FILE:"), "no marker line shows");
  assert.ok(!shown.includes("[dependencies]"), "the other file does not show");
  assert.equal(codeText(html), source, "the code holds the block's whole text");
  assert.match(html, /<pre class="nomi-out"><span data-nomi-recorded="">printed<\/span><\/pre>/);
  assert.match(html, /<span class="nomi-out-title">Output<\/span>/);

  // A block that opens on a file after a setup file; a block that draws;
  // a predict block; a goal lesson, whose goal is its solution's frame.
  const setupFirst = await build(fence("nomi-run", "", `// FILE: nomi.toml\n${toml}\n\n// FILE: main.nomi\n${program("x")}`, ""));
  assert.match(setupFirst, /<span class="nomi-tab">nomi\.toml<\/span><\/span><span class="nomi-tab-slot"><span class="nomi-tab is-active">main\.nomi/);
  assert.ok(visible(setupFirst).includes(program("x")) && !visible(setupFirst).includes("[package]"));

  const draws = await build(fence("nomi-run", "", source, frame(60)));
  assert.match(draws, /data-nomi-draws="1"/);
  assert.match(draws, /<div class="nomi-stage"><div class="nomi-out-head" data-pagefind-ignore=""><span class="nomi-out-title">Picture<\/span><span class="nomi-grid-button">Grid<\/span><span class="nomi-stage-where"><\/span><\/div><div class="nomi-stage-canvas" style="--stage-width:400;--stage-height:300"><\/div><div class="nomi-stage-grid" [^>]*>(<span class="nomi-grid-[xy][^"]*" style="[^"]*">-?\d+<\/span>){6}<\/div><\/div>/);
  assert.match(draws, /<span hidden data-nomi-frame="" data-pagefind-ignore="">Stage/);
  assert.doesNotMatch(draws, /nomi-stage-control|data-nomi-animates/, "a still has no time control");

  // An animation, whose record holds a later frame, has its time control
  // under its canvas, as the editor first shows it.
  const animates = await build(fence("nomi-run", "", source, `${frame(60)}\nlater frame:\nStage{width: 400, height: 300}\n${circle(70)}`));
  assert.match(animates, /data-nomi-animates="1"/);
  assert.match(animates, /<div class="nomi-stage-canvas" style="--stage-width:400;--stage-height:300"><\/div><div class="nomi-stage-grid" [\s\S]*?<\/div><div class="nomi-stage-control" style="--stage-width:400;--stage-height:300" data-pagefind-ignore=""><span class="nomi-hold-button is-held">Play<\/span><input type="range" class="nomi-stage-time" min="0" max="1000" value="0" disabled aria-hidden="true" tabindex="-1"><span class="nomi-stage-tick">tick 0<\/span><\/div><\/div>/);

  const predict = await build(fence("nomi-run", "predict", source, "printed"));
  assert.match(predict, /<div class="nomi-out-panel is-recorded is-predicting">/);
  assert.match(predict, /<div class="nomi-predict" data-pagefind-ignore=""><p>What will this do\? Decide, then look\.<\/p><span class="nomi-lesson-button">Show me<\/span><\/div>/);

  const lesson = await build([
    ...fence("nomi-run", "lesson", twoFiles("play.circle(30)"), frame(30)),
    ...fence("nomi-hint", "", "Change only the number."),
    ...fence("nomi-solution", "", twoFiles("play.circle(100)"), frame(100)),
  ]);
  assert.match(lesson, /data-nomi-lesson="1"/);
  assert.match(lesson, /<div class="nomi-goal-pair"><div class="nomi-stage"><div class="nomi-out-head" data-pagefind-ignore=""><span class="nomi-out-title">Goal<\/span><span class="nomi-stage-where"><\/span><\/div>[\s\S]*?<span class="nomi-out-title">Yours<\/span><span class="nomi-grid-button">Grid<\/span><span class="nomi-stage-where"><\/span><\/div>/);

  // A block whose program hands over a sound has a sound player in a
  // picture's place, its axis drawn from its record's length, and its
  // output before the sound section.
  const sounds = await build(fence("nomi-run", "", source, `beeped\nsound:\nseconds: 0.2\nVoice{start: 0.0, length: 0.2, source: "square", hertz: 440.0, slide_to: None, volume: 1.0, gains: []}`));
  assert.match(sounds, /data-nomi-sound="0.2"/);
  assert.doesNotMatch(sounds, /nomi-stage|data-nomi-draws/, "a sound is no picture");
  assert.match(sounds, /<div class="nomi-player"><div class="nomi-out-head" data-pagefind-ignore=""><span class="nomi-out-title">Sound<\/span>/);
  assert.match(sounds, /<span class="nomi-player-tick is-last" style="left:100%">200ms<\/span>/);
  assert.match(sounds, /<pre class="nomi-out"><span data-nomi-recorded="">beeped<\/span><\/pre>/);
  assert.doesNotMatch(visible(sounds), /Voice|seconds:/, "the sound section does not show");

  // A block with a file under a directory lists its files in a tree.
  const tree = await build(fence("nomi-run", "", `// FILE: main.nomi\n${program("x")}\n\n// FILE: lib/shapes.nomi\npub fn x() -> Int\n    1\nend\n\n// FILE: nomi.toml\n${toml}`, ""));
  assert.match(tree, /^<div class="nomi-interactive nomi-multifile nomi-has-tree is-static"><nav class="nomi-tree" aria-label="Files" data-pagefind-ignore=""><ul><li><span class="nomi-tree-folder" style="--depth:0">lib\/<\/span><ul><li><span class="nomi-tree-file" style="--depth:1">shapes\.nomi<\/span><\/li><\/ul><\/li><li><span class="nomi-tree-file is-active" style="--depth:0">main\.nomi<\/span><\/li><li><span class="nomi-tree-file is-setup" style="--depth:0">nomi\.toml<\/span><\/li><\/ul><\/nav>/);
  assert.match(tree, /<span class="nomi-path">main\.nomi<\/span>/);
});

// prehighlight.mjs highlights a runnable block's static view with
// renderFiles and the file firstFile names: the open file alone shows, and
// the element keeps the block's text.
test("a runnable block's highlighting shows only its open file", () => {
  const source = `// FILE: nomi.toml\n${toml}\n\n// FILE: main.nomi\n\n${program("x")}\n\n// FILE: notes.txt\nhi`;
  const sections = fileSections(source);
  const seen = [];
  const html = renderFiles(sections, (name, lang, text) => {
    seen.push(name);
    return `<b>${text}</b>`;
  }, firstFile(sections.files));
  assert.deepEqual(seen, ["main.nomi"]);
  assert.equal(visible(html), program("x"));
  assert.equal(html.replace(/<[^>]+>/g, ""), source);
});

// The page: blocks as the build writes them, each followed by a paragraph
// whose top the test reads, and a run worker faked to answer each message.
const blocks = [
  ["plain", fence("nomi-run", "", twoFiles("play.circle(60)"), "Circle drawn\nok 1 test")],
  ["manual", fence("nomi-run", "manual", twoFiles("play.circle(60)"), "Circle drawn")],
  ["draws", fence("nomi-run", "", twoFiles("play.circle(60)"), frame(60))],
  ["sounds", fence("nomi-run", "", twoFiles("play.circle(60)"), `sound:\nseconds: 0.2\nVoice{start: 0.0, length: 0.2, source: "square", hertz: 440.0, slide_to: None, volume: 1.0, gains: []}`)],
  // An animation, whose record holds a later frame, and a goal lesson whose
  // goal moves: each has a time control under its pictures.
  ["animates", fence("nomi-run", "", twoFiles("play.circle(60)"), `${frame(60)}\nlater frame:\nStage{width: 400, height: 300}\n${circle(70)}`)],
  [
    "moving goal lesson",
    [
      ...fence("nomi-run", "lesson", twoFiles("play.circle(30)"), frame(30)),
      ...fence("nomi-solution", "", twoFiles("play.circle(100)"), `${frame(100)}\nlater frame:\nStage{width: 400, height: 300}\n${circle(110)}`),
    ],
  ],
  ["predict", fence("nomi-run", "predict", twoFiles("play.rectangle(20, 200)"), frame(0))],
  [
    "goal lesson",
    [
      ...fence("nomi-run", "lesson", twoFiles("play.circle(30)"), frame(30)),
      ...fence("nomi-hint", "", "Change only the number."),
      ...fence("nomi-solution", "", twoFiles("play.circle(100)"), frame(100)),
    ],
  ],
  ["tree", fence("nomi-run", "", `// FILE: main.nomi\n${program("x")}\n\n// FILE: lib/shapes.nomi\npub fn x() -> Int\n    1\nend\n\n// FILE: nomi.toml\n${toml}`, "x")],
  ["stops", fence("nomi-run", "error", twoFiles("play.circle(60)"), "partial\nerror: boom")],
  ["one file", fence("nomi-run", "", program("play.circle(60)"), "Circle drawn")],
];

const WORKER = `
window.Worker = class {
  postMessage(m) {
    setTimeout(() => {
      const send = (data) => this.onmessage && this.onmessage({ data });
      if (m.op === "sem") send({ id: m.id, op: "sem", semtokens: m.files ? {} : [] });
      else if (m.op === "format") send({ id: m.id, op: "format", output: m.source, error: "" });
      else if (m.op === "hover") send({ id: m.id, op: "hover", markdown: "" });
    }, 0);
  }
  terminate() {}
};`;

test("a block of several files takes the same room before its editor opens as after", async (t) => {
  const chrome = findChrome();
  if (!chrome) return t.skip("no Chrome; NOMI_CHROME names its binary");
  if (!existsSync(join(TOUR, "public/nomi/web-tree-sitter.js"))) {
    return t.skip("public/nomi/ is not staged; run scripts/build-tour-wasm.sh");
  }
  const body = [];
  // A heading ends each block's text, as on a page: what follows a predict
  // block up to the next heading is held until Show me.
  const heading = (s) => ({ type: "element", tagName: "h2", properties: {}, children: [{ type: "text", value: s }] });
  for (const [name, nodes] of blocks) body.push(...nodes, paragraph(name), heading(name));
  const page = `<!doctype html>
<html data-theme="light"><head><meta charset="utf-8">
<link rel="stylesheet" href="/tour.css">
<script>${WORKER}</script>
</head><body><main class="sl-markdown-content" style="max-width: 46rem; margin: 0 auto">${await build(body)}</main></body></html>`;
  const server = await serve(page);
  const profile = mkdtempSync(join(tmpdir(), "nomi-tour-chrome-"));
  let browser = null;
  try {
    browser = await openPage(chrome, `http://127.0.0.1:${server.address().port}/`, profile);
    // Each block's height, and where the text after it starts: the
    // paragraph's top less the block's.
    const measure = `(() => [...document.querySelectorAll("p.after")].map((p) => {
      let block = (p.closest(".nomi-predict-answer") ?? p).previousElementSibling;
      while (block && !block.matches(".nomi-interactive, pre, .nomi-lesson-bar")) block = block.previousElementSibling;
      const widget = block.matches(".nomi-lesson-bar") ? block.previousElementSibling : block;
      const box = widget.getBoundingClientRect();
      // Where the picture's Grid button is, from the block's top left.
      const grid = widget.querySelector(".nomi-grid-button")?.getBoundingClientRect();
      const at = grid && grid.width > 0 ? [Math.round(grid.left - box.left), Math.round(grid.top - box.top)] : null;
      // A predict block's paragraph is held, so its heading marks the place.
      const mark = p.closest(".nomi-predict-answer")?.nextElementSibling ?? p;
      // Where each row of the tree of files is, from the block's top: the
      // tree's box has a set height, so rows can spread inside it unseen.
      const tree = [...widget.querySelectorAll(".nomi-tree-folder, .nomi-tree-file")]
        .filter((x) => x.getBoundingClientRect().height > 0)
        .map((x) => Math.round(x.getBoundingClientRect().top - box.top));
      return { name: p.textContent, height: Math.round(box.height), below: Math.round(mark.getBoundingClientRect().top - box.top), grid: at, tree };
    }))()`;
    // At a desktop's width and at a phone's, where a file tree is a menu.
    for (const width of [1200, 390]) {
    await browser.send("Emulation.setDeviceMetricsOverride", { width, height: 2400, deviceScaleFactor: 1, mobile: false });
    await browser.evaluate(`window.stale = true; location.reload()`);
    for (let i = 0; (await browser.evaluate(`!window.stale && document.readyState === "complete"`).catch(() => false)) !== true; i++) {
      if (i === 200) throw new Error("the page did not reload");
      await new Promise((r) => setTimeout(r, 50));
    }
    const before = await browser.evaluate(measure);
    await browser.evaluate(`(async () => {
      await import("/nomi/tour-client.mjs");
      const widgets = () => document.querySelectorAll(".nomi-interactive:not(.is-static):not(.nomi-solution-files)").length;
      for (let i = 0; !(widgets() === ${blocks.length} && !document.querySelector(".is-static, main > pre")); i++) {
        if (i === 300) throw new Error("the editors did not open: " + widgets() + " of ${blocks.length}");
        // A block opens as it nears the window.
        window.scrollTo(0, (i % 20) * 400);
        await new Promise((r) => setTimeout(r, 50));
      }
      await new Promise((r) => setTimeout(r, 300));
    })()`);
    const after = await browser.evaluate(measure);
    const rows = before.map((b, i) => ({ ...b, after: after[i].height, belowAfter: after[i].below, gridAfter: after[i].grid, treeAfter: after[i].tree }));
    t.diagnostic(`${width}px: ${JSON.stringify(rows)}`);
    for (const r of rows) {
      // A block of one file is a plain code block until its editor opens.
      // A block whose run stops shows its record as printed, and the editor
      // sets the failure apart (.nomi-stop), taller by its padding (6px)
      // and by a line where its label makes it wrap.
      if (r.name === "one file" || r.name === "stops") continue;
      assert.ok(Math.abs(r.belowAfter - r.below) <= 4, `${width}px, ${r.name}: the text after the block moves from ${r.below}px below its top to ${r.belowAfter}px`);
      if (r.tree.length && r.tree.length === r.treeAfter.length) {
        const moved = r.tree.findIndex((top, i) => Math.abs(top - r.treeAfter[i]) > 2);
        assert.equal(moved, -1, `${width}px, ${r.name}: the tree's rows move from ${r.tree} to ${r.treeAfter}`);
      }
      if (r.grid || r.gridAfter) {
        assert.ok(r.grid && r.gridAfter && Math.abs(r.grid[0] - r.gridAfter[0]) <= 1 && Math.abs(r.grid[1] - r.gridAfter[1]) <= 1, `${width}px, ${r.name}: the Grid button moves from ${r.grid} to ${r.gridAfter}`);
      }
    }
    }
  } finally {
    await browser?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
