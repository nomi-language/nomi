// A ```nomi-step fence right after an `<!-- edit here -->` line is the
// build block's program after that step. The build takes it out of the
// page's flow and keeps its text, hidden, in the marker's place
// (rehype-shiki.mjs's stepAfter), and leaves one anywhere else as a plain
// code block. The first test holds the build's HTML to that. The second
// loads tour-client.mjs into headless Chrome, with a run worker faked to
// record each message: the place's header shows "Reset to this step" only
// while the widget is open in a place with a program, one press makes it ask
// "Are you sure?", Escape or leaving the button takes that back and
// leaves the reader's text, and a second press types the step's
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

const BUTTON = '<div class="nomi-edit-head" hidden data-pagefind-ignore="">Your program</div><div class="nomi-edit-here" hidden data-pagefind-ignore=""><span class="nomi-edit-file"></span></div>';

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
const reset = (id) => places(id).map((p) => p.querySelector(":scope > .nomi-edit-head > .nomi-reset")).find(Boolean);
const bring = async (id, at) => {
  places(id)[at].querySelector(":scope > .nomi-edit-here .nomi-edit-tab").click();
  await waitFor("the move to place " + at, () => places(id)[at].classList.contains("is-held"));
};
`;

test("Reset to this step asks, and then puts the step's program in the editor as an edit", async (t) => {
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
      await waitFor("the reset where the block was written", () => reset(1));
      const collapsed = shown(reset(1));
      await bring(1, 0);
      const atFirst = shown(reset(1));
      window.written = places(1)[0].querySelector("textarea").value;
      await bring(1, 1);
      const atPlain = shown(reset(1));
      await bring(1, 2);
      return { collapsed, atFirst, atPlain, atStep: shown(reset(1)), label: reset(1).textContent, inHead: reset(1).parentElement === places(1)[2].querySelector(":scope > .nomi-edit-head") };
    })()`);
    assert.equal(first.collapsed, false, "no reset while the block is collapsed where it was written");
    assert.equal(first.atFirst, true, "the reset in the block's own place, for the program as written");
    assert.equal(first.atPlain, false, "no reset at a marker with no step program");
    assert.equal(first.atStep, true, "the reset at the step with a program");
    assert.equal(first.label, "Reset to this step");
    assert.ok(first.inHead, "the reset is in the header of the place that holds the block");

    // The reader types at the top of the editor, then asks and leaves it.
    await page.evaluate(`(() => { const ta = document.querySelector('.nomi-edit-place[data-nomi-build="1"] textarea'); ta.focus(); ta.setSelectionRange(0, 0); })()`);
    await page.send("Input.insertText", { text: "// mine\n" });
    const asked = await page.evaluate(`(async () => {${IN_PAGE}
      const ta = widget(1).querySelector("textarea");
      reset(1).focus();
      reset(1).click();
      const sure = reset(1).textContent;
      ta.focus();
      return { sure, after: reset(1).textContent, text: ta.value };
    })()`);
    assert.deepEqual(asked, { sure: "Are you sure?", after: "Reset to this step", text: "// mine\n" + one }, "one press asks, and leaving the button changes nothing");

    await page.evaluate(`(async () => {${IN_PAGE} reset(1).focus(); reset(1).click(); })()`);
    await page.send("Input.dispatchKeyEvent", { type: "keyDown", key: "Escape", code: "Escape", windowsVirtualKeyCode: 27 });
    const escaped = await page.evaluate(`(async () => {${IN_PAGE}
      return { label: reset(1).textContent, text: widget(1).querySelector("textarea").value };
    })()`);
    assert.deepEqual(escaped, { label: "Reset to this step", text: "// mine\n" + one }, "Escape takes the question back and leaves the reader's text");

    const replaced = await page.evaluate(`(async () => {${IN_PAGE}
      const ta = widget(1).querySelector("textarea");
      reset(1).click();
      reset(1).click();
      const focused = document.activeElement === ta;
      const doing = { label: reset(1).textContent, disabled: reset(1).disabled, flash: widget(1).classList.contains("is-reset") };
      await waitFor("the edit's run", () => window.posted.some((m) => m.source === ta.value));
      await waitFor("the button as it was", () => reset(1).textContent === "Reset to this step");
      return { text: ta.value, doing, after: { disabled: reset(1).disabled, flash: widget(1).classList.contains("is-reset") }, focused };
    })()`);
    assert.equal(replaced.text, stepOne, "a second press makes the editor's text the step's program");
    assert.deepEqual(replaced.doing, { label: "Resetting...", disabled: true, flash: true }, "the button says so and the editor flashes");
    assert.deepEqual(replaced.after, { disabled: false, flash: false }, "and then both are as they were");
    assert.ok(replaced.focused, "the editor has focus");

    // Moving away takes the question back and hides the reset.
    const away = await page.evaluate(`(async () => {${IN_PAGE}
      reset(1).click();
      await bring(1, 1);
      return { shown: shown(reset(1)), label: reset(1).textContent };
    })()`);
    assert.deepEqual(away, { shown: false, label: "Reset to this step" }, "a place with no step program hides the reset");

    // Back where it was written, the reset gives the program as written.
    const fresh = await page.evaluate(`(async () => {${IN_PAGE}
      await bring(1, 0);
      const ta = widget(1).querySelector("textarea");
      const before = ta.value;
      reset(1).click();
      reset(1).click();
      return { shown: shown(reset(1)), changed: before !== window.written, text: ta.value === window.written };
    })()`);
    assert.deepEqual(fresh, { shown: true, changed: true, text: true }, "the reset in the block's own place puts back the program as written");

    // A block of several files takes each of the step's files by its name.
    const files = await page.evaluate(`(async () => {${IN_PAGE}
      await bring(2, 1);
      reset(2).click();
      reset(2).click();
      return Object.fromEntries([...widget(2).querySelectorAll("textarea")].map((ta) => [ta.dataset.file, ta.value]));
    })()`);
    assert.deepEqual(files, { "main.nomi": stepOne, "nomi.toml": toml }, "each file of the step in the editor of its name");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
