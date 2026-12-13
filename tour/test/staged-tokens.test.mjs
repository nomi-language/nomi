// A page that is only read never loads the compiler. The build stages the
// analyzer's answer for each ```nomi-run block (prehighlight.mjs, a
// nomi/sem/<hash>.json the block's <pre> names), and the editor colors the
// block from it while its code is what the page was built with
// (tour-client.mjs's requestSem). The test builds a page of three blocks
// as the build does (rehype-shiki.mjs, then prehighlight.mjs with the
// staged wasm): one file, two files in a frame block, and a block that
// draws. It loads the page into headless Chrome with the real run worker,
// and holds that the blocks show the analyzer's colors, the frame block
// its muted frame, and the drawing block its recorded frame, drawn by the
// drawing runner, with no request for nomi.wasm.gz; and that an edit,
// which runs the block, loads it. It needs the staged assets in public/nomi/
// (scripts/build-tour-wasm.sh) and Chrome (NOMI_CHROME names its binary),
// and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TOUR, built, fence, findChrome, openPage, serve } from "./chrome.mjs";

// greeting is colored as a variable (tok-var) by the analyzer alone: the
// grammar's captures give a name read in a body no class.
const program = 'import std::io\n\nfn main()\n    greeting = "hi"\n    io.println(greeting)\nend';
const twoFiles = `// FILE: main.nomi\n${program}\n\n// FILE: nomi.toml\n[package]\nname = "hi"`;
const toml = '[package]\nname = "picture"\nentry_points = ["main"]\n\n[dependencies]\nplay = { dir = "tour_packages/play" }';
const draws = `// FILE: main.nomi\nimport play\n\nfn main()\n    size = 60.0\n    play.circle(size) |> play.show()\nend\n\n// FILE: nomi.toml\n${toml}`;
const frame = "first frame:\nStage{width: 400, height: 300}\nCircle{radius: 60.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}";

const IN_PAGE = `
const waitFor = async (what, ok) => {
  for (let i = 0; i < 600; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what);
};
const widgets = () => [...document.querySelectorAll(".nomi-interactive:not(.is-static)")];
const layer = (w) => w.querySelector(".nomi-editor:not([hidden]) .nomi-hl");
`;

test("a block shows the analyzer's colors from the staged answer, and loads the compiler only once edited", async (t) => {
  const chrome = findChrome();
  if (!chrome) return t.skip("no Chrome; NOMI_CHROME names its binary");
  if (!existsSync(join(TOUR, "public/nomi/nomi.wasm.gz"))) {
    return t.skip("public/nomi/ is not staged; run scripts/build-tour-wasm.sh");
  }
  const { prehighlighter } = await import("../prehighlight.mjs");
  const processHtml = await prehighlighter();
  const staged = {};
  const blocks = [...fence("nomi-run", "", program, "hi"), ...fence("nomi-run", "frame", twoFiles, "hi"), ...fence("nomi-run", "", draws, frame)];
  const html = processHtml(await built(blocks), (path, contents) => {
    if (path.startsWith("sem/")) staged[`/nomi/${path}`] = contents;
  });
  assert.equal(Object.keys(staged).length, 3, "each block has its answer staged");
  for (const answer of Object.values(staged)) {
    assert.match(answer, /"type":"variable"/, "the analyzer marks greeting and size as variables");
  }
  assert.equal((html.match(/data-nomi-sem="[0-9a-f]{16}"/g) || []).length, 3, "each block names its answer");

  const page = `<!doctype html><html><head><meta charset="utf-8"><script type="module" src="/nomi/tour-client.mjs"></script></head><body>${html}</body></html>`;
  const server = await serve(page, staged);
  const profile = mkdtempSync(join(tmpdir(), "nomi-tour-chrome-"));
  let browser = null;
  try {
    browser = await openPage(chrome, `http://127.0.0.1:${server.address().port}/`, profile);
    const loaded = await browser.evaluate(`(async () => {${IN_PAGE}
      await waitFor("the editors colored", () =>
        widgets().length === 3 && widgets().every((w) => layer(w)?.querySelector(".tok-var")));
      await new Promise((r) => setTimeout(r, 500));
      return widgets().map((w) => ({ variable: !!layer(w).querySelector(".tok-var"), frame: !!layer(w).querySelector(".nomi-frame") }));
    })()`);
    assert.deepEqual(loaded, [{ variable: true, frame: false }, { variable: true, frame: true }, { variable: true, frame: false }], "the blocks have the analyzer's colors, and the frame block its frame");
    const asked = (path) => server.requests.includes(path);
    for (const path of Object.keys(staged)) assert.ok(asked(path), `the page fetched ${path}`);
    // The drawing block's recorded frame is replayed on the page, so a page
    // that is only read loads neither the drawing runner nor the compiler.
    await new Promise((r) => setTimeout(r, 1500));
    assert.ok(!asked("/nomi/nomi-draw.wasm.gz"), "the page did not load the drawing runner: " + server.requests.join(" "));
    assert.ok(!asked("/nomi/nomi.wasm.gz"), "the page did not load the compiler: " + server.requests.join(" "));

    await browser.evaluate(`(async () => {${IN_PAGE}
      const ta = widgets()[0].querySelector("textarea");
      ta.value = ta.value.replace('"hi"', '"there"');
      ta.dispatchEvent(new Event("input"));
    })()`);
    for (let i = 0; i < 600 && !asked("/nomi/nomi.wasm.gz"); i++) await new Promise((r) => setTimeout(r, 50));
    assert.ok(asked("/nomi/nomi.wasm.gz"), "an edit loads the compiler");
  } finally {
    await browser?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
