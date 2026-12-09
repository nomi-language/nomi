// A ```nomi-step fence right after an `<!-- edit here -->` line is the
// build block's program after that step. The build takes it out of the
// page's flow and keeps its text, hidden, in the marker's place
// (rehype-shiki.mjs's stepAfter), and leaves one anywhere else as a plain
// code block. The first test holds the build's HTML to that. The second
// loads tour-client.mjs into headless Chrome, with a run worker faked to
// record each message: the widget's bar shows Stuck? only while the widget
// is in a place with a step program, Keep mine and Escape close the row
// Stuck? opens and leave the reader's text, and Replace types the step's
// program into the editor, each file into the editor of its name, which
// runs it as an edit does, and focuses the editor (offerStep). It needs
// the staged assets in public/nomi/ (scripts/build-tour-wasm.sh) and
// Chrome (NOMI_CHROME names its binary), and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TOUR, built, fence, findChrome, openPage, serve } from "./chrome.mjs";

const one = "fn main()\n    dbg 1\nend";
const oneRecord = "dbg line 2: 1 = 1";
const stepOne = "fn main()\n    dbg 2\nend";
const toml = `[package]\nname = "two"\nentry_points = ["main"]`;
const two = (main) => `// FILE: main.nomi\n${main}\n\n// FILE: nomi.toml\n${toml}`;

const para = (value) => ({ type: "element", tagName: "p", properties: {}, children: [{ type: "text", value }] });
const blank = { type: "text", value: "\n\n" };
const marker = { type: "comment", value: " edit here " };
const stepFence = (source) => fence("nomi-step", "", source);

const BUTTON = '<button type="button" class="nomi-edit-here" hidden data-pagefind-ignore=""><span class="nomi-edit-label">Your program</span><span class="nomi-edit-file"></span><span class="nomi-edit-open">Open here</span></button>';

test("a step fence after a marker is kept hidden in the marker's place, and one anywhere else stays a code block", async () => {
  const html = await built([
    ...fence("nomi-run", "build", one, oneRecord),
    para("Print two."),
    marker,
    blank,
    ...stepFence(stepOne),
    para("Not a step."),
    marker,
    para("Text between."),
    ...stepFence("fn main()\n    dbg 3\nend"),
  ]);
  const kept = `<div class="nomi-edit-place" data-nomi-build="1">${BUTTON}<div hidden data-nomi-step="" data-pagefind-ignore="">${stepOne}</div></div>`;
  assert.ok(html.includes(kept), `the step in its place, after the button:\n${html}`);
  assert.equal(html.split("data-nomi-step").length, 2, "one step kept");
  assert.equal(html.split("dbg 2").length, 2, "the kept step is not also in the flow");
  assert.ok(html.includes(`<div class="nomi-edit-place" data-nomi-build="1">${BUTTON}</div><p>Text between.</p>`), "a marker with text after it keeps no step");
  assert.match(html, /<pre><code class="language-nomi-step">fn main\(\)\n {4}dbg 3\nend\n<\/code><\/pre>$/, "a step fence after text stays a code block");
});

const PAGE = `<!doctype html>
<html><head><meta charset="utf-8">
<link rel="stylesheet" href="/tour.css">
<script>
window.posted = [];
window.Worker = class {
  constructor() {
    window.worker = this;
  }
  postMessage(m) {
    window.posted.push(m);
    setTimeout(() => {
      if (m.op === "sem" && this.onmessage) this.onmessage({ data: { id: m.id, op: "sem", semtokens: [] } });
    }, 0);
  }
  terminate() {}
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
${await built([
  ...fence("nomi-run", "build", one, oneRecord),
  para("A step with no program."),
  marker,
  para("A step with one."),
  marker,
  blank,
  ...stepFence(stepOne),
  ...fence("nomi-run", "build", two(one), oneRecord),
  para("Print two."),
  marker,
  ...stepFence(two(stepOne)),
])}
</body></html>`;

const IN_PAGE = `
const waitFor = async (what, ok, tries = 300) => {
  for (let i = 0; i < tries; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what + ": " + JSON.stringify(window.posted));
};
const places = (id) => [...document.querySelectorAll('.nomi-edit-place[data-nomi-build="' + id + '"]')];
const widget = (id) => places(id).map((p) => p.querySelector(":scope > .nomi-interactive")).find(Boolean);
const shown = (el) => Boolean(el) && !el.hidden && el.getClientRects().length > 0;
const stuck = (id) => widget(id)?.querySelector(".nomi-stuck");
const row = (id) => widget(id)?.querySelector(".nomi-stuck-row");
const bring = async (id, at) => {
  places(id)[at].querySelector(":scope > .nomi-edit-here").click();
  await waitFor("the move to place " + at, () => places(id)[at].querySelector(":scope > .nomi-interactive"));
};
`;

test("Stuck? offers a step's program, and Replace puts it in the editor as an edit", async (t) => {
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
    const first = await page.evaluate(`(async () => {${IN_PAGE}
      await waitFor("the first block's editor", () => places(1)[0].querySelector("textarea"));
      const atFirst = shown(stuck(1));
      await bring(1, 1);
      const atPlain = shown(stuck(1));
      await bring(1, 2);
      const controls = widget(1).querySelector(".nomi-bar .nomi-live-controls");
      return { atFirst, atPlain, atStep: shown(stuck(1)), label: stuck(1).textContent, before: stuck(1).parentElement === controls.parentElement && !controls.contains(stuck(1)), row: shown(row(1)) };
    })()`);
    assert.equal(first.atFirst, false, "no Stuck? in the block's own place");
    assert.equal(first.atPlain, false, "no Stuck? at a marker with no step program");
    assert.equal(first.atStep, true, "Stuck? at the step with a program");
    assert.equal(first.label, "Stuck?");
    assert.ok(first.before, "Stuck? is in the bar, outside its icon buttons");
    assert.equal(first.row, false, "the row is closed until Stuck? is pressed");

    // The reader types at the top of the editor, then asks and keeps it.
    await page.evaluate(`(() => { const ta = document.querySelector('.nomi-edit-place[data-nomi-build="1"] textarea'); ta.focus(); ta.setSelectionRange(0, 0); })()`);
    await page.send("Input.insertText", { text: "// mine\n" });
    const kept = await page.evaluate(`(async () => {${IN_PAGE}
      stuck(1).click();
      const opened = shown(row(1)) && row(1).previousElementSibling.matches(".nomi-bar");
      const prompt = row(1).querySelector(".nomi-stuck-prompt").textContent;
      const buttons = [...row(1).querySelectorAll("button")].map((b) => b.textContent);
      row(1).querySelector(".nomi-stuck-keep").click();
      return { opened, prompt, buttons, closed: !shown(row(1)), text: widget(1).querySelector("textarea").value };
    })()`);
    assert.ok(kept.opened, "Stuck? opens the row under the bar");
    assert.equal(kept.prompt, "Replace your program with this step's?");
    assert.deepEqual(kept.buttons, ["Replace", "Keep mine"]);
    assert.ok(kept.closed, "Keep mine closes the row");
    assert.equal(kept.text, "// mine\n" + one, "Keep mine leaves the reader's text");

    await page.evaluate(`(async () => {${IN_PAGE} stuck(1).click(); })()`);
    await page.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
    const escaped = await page.evaluate(`(async () => {${IN_PAGE}
      return { closed: !shown(row(1)), text: widget(1).querySelector("textarea").value };
    })()`);
    assert.deepEqual(escaped, { closed: true, text: "// mine\n" + one }, "Escape closes the row and leaves the reader's text");

    const replaced = await page.evaluate(`(async () => {${IN_PAGE}
      const ta = widget(1).querySelector("textarea");
      stuck(1).click();
      row(1).querySelector(".nomi-stuck-replace").click();
      const focused = document.activeElement === ta;
      await waitFor("the edit's run", () => window.posted.some((m) => m.source === ta.value));
      return { text: ta.value, closed: !shown(row(1)), focused };
    })()`);
    assert.equal(replaced.text, stepOne, "Replace makes the editor's text the step's program");
    assert.ok(replaced.closed, "Replace closes the row");
    assert.ok(replaced.focused, "the editor has focus");

    // Moving away closes the row and hides Stuck?.
    const away = await page.evaluate(`(async () => {${IN_PAGE}
      stuck(1).click();
      await bring(1, 1);
      return { stuck: shown(stuck(1)), row: shown(row(1)) };
    })()`);
    assert.deepEqual(away, { stuck: false, row: false }, "a place with no step program hides Stuck? and its row");

    // A block of several files takes each of the step's files by its name.
    const files = await page.evaluate(`(async () => {${IN_PAGE}
      await bring(2, 1);
      stuck(2).click();
      row(2).querySelector(".nomi-stuck-replace").click();
      return Object.fromEntries([...widget(2).querySelectorAll("textarea")].map((ta) => [ta.dataset.file, ta.value]));
    })()`);
    assert.deepEqual(files, { "main.nomi": stepOne, "nomi.toml": toml }, "each file of the step in the editor of its name");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
