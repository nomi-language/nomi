// An editor's completion popup opens after the reader types a `.` or an
// identifier character and pauses, or at once on Ctrl+Space; filters its
// list on the page while the reader types within the word; takes Up, Down,
// Enter, Tab and Esc only while it is open; and inserts the accepted item as
// a typed edit. The test loads tour-client.mjs and tour.css into headless
// Chrome over the DevTools protocol, on a page holding a single-file block
// and a two-file block whose second tab is read-only, with a run worker
// faked to record each message and to answer a completion after `play.`
// with play's members. Keys are pressed through Input.dispatchKeyEvent, as
// a keyboard presses them. It needs the staged assets in public/nomi/
// (scripts/build-tour-wasm.sh) and Chrome (NOMI_CHROME names its binary),
// and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TOUR, findChrome, openPage, serve } from "./chrome.mjs";

const single = "fn main()\n    \n    x\n    x\n    x\n    x\n    x\nend";
const multi = "// FILE: main.nomi\nfn main()\n    \nend\n\n// FILE: helper.nomi\nfn helper()\n    \nend";

const PAGE = `<!doctype html>
<html data-theme="light"><head><meta charset="utf-8">
<link rel="stylesheet" href="/tour.css">
<script>
window.posted = [];
window.answered = 0;
window.completeDelay = 0;
const members = [
  { label: "show", kind: "function", detail: "fn show(picture: Picture)" },
  { label: "decimal", kind: "function", detail: "fn decimal(n: Int) -> Picture" },
  { label: "circle", kind: "function", detail: "fn circle(radius: Int) -> Picture", doc: "A circle with its center at 0, 0.\\n\\nIts outline is none." },
  { label: "square", kind: "function", detail: "fn square(side: Int) -> Picture" },
  { label: "Picture", kind: "type", detail: "type Picture" },
];
// complete answers play's members after "play.", else the names main and
// match, each replacing the word before the cursor.
const complete = (m) => {
  const files = {};
  for (const part of m.source.split(/^\\/\\/ FILE: /m).filter(Boolean)) {
    const nl = part.indexOf("\\n");
    files[part.slice(0, nl)] = part.slice(nl + 1);
  }
  const before = files[m.file].split("\\n")[m.line - 1].slice(0, m.col - 1);
  const member = /play\\.(\\w*)$/.exec(before);
  const word = /\\w*$/.exec(before)[0];
  const from = before.length - (member ? member[1].length : word.length);
  const items = member ? members : [{ label: "main", kind: "function" }, { label: "match", kind: "keyword" }];
  return items.map((it) => ({ ...it, insert: it.label, from, to: before.length }));
};
window.Worker = class {
  postMessage(m) {
    window.posted.push(m);
    const send = (data) => this.onmessage && this.onmessage({ data });
    if (m.op === "complete") {
      setTimeout(() => {
        window.answered++;
        send({ id: m.id, op: "complete", items: complete(m), cut: false });
      }, window.completeDelay);
      return;
    }
    setTimeout(() => {
      if (m.op === "sem") send({ id: m.id, op: "sem", semtokens: m.files ? {} : [] });
      else if (m.op === "format") send({ id: m.id, op: "format", output: m.source, error: "" });
      else if (m.op === "hover") send({ id: m.id, op: "hover", markdown: "" });
      else {
        send({ id: m.id, kind: "start" });
        send({ id: m.id, kind: "sem", semtokens: m.files ? {} : [] });
        send({ id: m.id, kind: "run", output: "", error: "", stage: "" });
      }
    }, 0);
  }
  terminate() {}
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
<div style="height: 600px"></div>
<pre class="nomi-tour"><code class="language-nomi-run">${single}
</code></pre>
<pre class="nomi-tour" data-nomi-read-only="helper.nomi"><code class="language-nomi-run">${multi}
</code></pre>
<div style="height: 3000px"></div>
</body></html>`;

const IN_PAGE = `
const waitFor = async (what, ok) => {
  for (let i = 0; i < 200; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 25));
  }
  throw new Error("timed out waiting for " + what);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
// The editors in page order, kept once all three are there: the large view
// moves its block to the end of the page.
const editors = () => {
  if (window.editors) return window.editors;
  const found = [...document.querySelectorAll(".nomi-interactive textarea.nomi-src")];
  if (found.length === 3) window.editors = found;
  return found;
};
const popup = () => document.querySelector(".nomi-complete");
const isOpen = () => !!popup() && !popup().hidden;
const asks = () => window.posted.filter((m) => m.op === "complete");
const runs = () => window.posted.filter((m) => !m.op);
const labels = () => [...popup().querySelectorAll("[role=option]")].map((li) => li.querySelector(".nomi-complete-label").textContent);
const aria = (ta) => ({
  role: ta.getAttribute("role"),
  expanded: ta.getAttribute("aria-expanded"),
  controls: ta.getAttribute("aria-controls"),
  active: ta.getAttribute("aria-activedescendant"),
});
// at puts the cursor at the end of line n (from 1) of editor i, focused.
const at = (i, n, text) => {
  const ta = editors()[i];
  if (text !== undefined) {
    ta.value = text;
    ta.dispatchEvent(new Event("input"));
  }
  ta.focus({ preventScroll: true });
  const lines = ta.value.split("\\n");
  const end = lines.slice(0, n).join("\\n").length;
  ta.setSelectionRange(end, end);
};
const line = (i, n) => editors()[i].value.split("\\n")[n - 1];
`;

const KEYS = {
  ArrowDown: { code: "ArrowDown", windowsVirtualKeyCode: 40 },
  ArrowUp: { code: "ArrowUp", windowsVirtualKeyCode: 38 },
  ArrowLeft: { code: "ArrowLeft", windowsVirtualKeyCode: 37 },
  Enter: { code: "Enter", windowsVirtualKeyCode: 13, text: "\r" },
  Tab: { code: "Tab", windowsVirtualKeyCode: 9 },
  Escape: { code: "Escape", windowsVirtualKeyCode: 27 },
};

test("an editor's completion opens on a pause or Ctrl+Space, filters as the reader types, and takes its keys only while open", async (t) => {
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
    const run = (body) => page.evaluate(`(async () => {${IN_PAGE}${body}})()`);
    const press = async (key, modifiers = 0) => {
      const k = KEYS[key];
      await page.send("Input.dispatchKeyEvent", { type: "keyDown", key, modifiers, ...k });
      await page.send("Input.dispatchKeyEvent", { type: "keyUp", key, modifiers, code: k.code, windowsVirtualKeyCode: k.windowsVirtualKeyCode });
    };
    const type = async (text) => {
      for (const ch of text) {
        await page.send("Input.dispatchKeyEvent", { type: "keyDown", key: ch, text: ch, unmodifiedText: ch });
        await page.send("Input.dispatchKeyEvent", { type: "keyUp", key: ch });
      }
    };
    const ctrlSpace = async () => {
      const k = { key: " ", code: "Space", windowsVirtualKeyCode: 32, modifiers: 2 };
      await page.send("Input.dispatchKeyEvent", { type: "keyDown", ...k });
      await page.send("Input.dispatchKeyEvent", { type: "keyUp", ...k });
    };

    await run(`await waitFor("the editors", () => editors().length === 3 && runs().length > 0);`);
    const attached = await run(`return editors().map((ta) => ta.getAttribute("role"));`);
    assert.deepEqual(attached, ["combobox", "combobox", null], "every editable Nomi editor is a combobox, and the read-only tab is not");

    // Typing `play.` asks after the pause, once, and the answer opens.
    await run(`at(0, 2);`);
    await type("play.");
    const typed = await run(`return { asks: asks().length, open: isOpen() };`);
    assert.deepEqual(typed, { asks: 0, open: false }, "nothing is asked before the pause");
    const opened = await run(`
      await waitFor("the list", isOpen);
      const ta = editors()[0];
      const li = popup().querySelector("[role=option]");
      const r = popup().getBoundingClientRect();
      const t = ta.getBoundingClientRect();
      const ask = asks()[0];
      return {
        asks: asks().length,
        file: ask.file, line: ask.line, col: ask.col,
        source: ask.source.startsWith("// FILE: main.nomi\\nfn main()\\n    play."),
        labels: labels(),
        aria: aria(ta),
        first: { id: li.id, selected: li.getAttribute("aria-selected"), name: li.getAttribute("aria-label") },
        listbox: popup().querySelector("#" + ta.getAttribute("aria-controls")).getAttribute("role"),
        focused: document.activeElement === ta,
        below: r.top >= t.top + parseFloat(getComputedStyle(ta).paddingTop) + 2 * parseFloat(getComputedStyle(ta).lineHeight) - 0.5,
        inside: r.left >= ta.closest(".nomi-editor").getBoundingClientRect().left,
      };`);
    assert.deepEqual(opened, {
      asks: 1,
      file: "main.nomi", line: 2, col: 10,
      source: true,
      labels: ["show", "decimal", "circle", "square", "Picture"],
      aria: { role: "combobox", expanded: "true", controls: "nomi-complete-list", active: opened.first.id },
      first: { id: opened.first.id, selected: "true", name: "show, fn show(picture: Picture)" },
      listbox: "listbox",
      focused: true,
      below: true,
      inside: true,
    });

    // Typing on within the word filters on the page: prefix matches first.
    await type("ci");
    const filtered = await run(`return { asks: asks().length, labels: labels(), typed: popup().querySelector(".nomi-complete-typed").textContent, doc: popup().querySelector(".nomi-complete-doc").textContent.trim() };`);
    assert.deepEqual(filtered, { asks: 1, labels: ["circle", "decimal"], typed: "ci", doc: "A circle with its center at 0, 0." });

    // Down then Enter inserts the second item over the typed part, as a typed
    // edit: the live block runs it, and undo takes it back.
    await press("ArrowDown");
    const moved = await run(`const ta = editors()[0]; return { active: ta.getAttribute("aria-activedescendant"), selected: [...popup().querySelectorAll("[role=option]")].map((li) => li.getAttribute("aria-selected")) };`);
    assert.deepEqual(moved.selected, ["false", "true"]);
    await press("Enter");
    const accepted = await run(`
      const ta = editors()[0];
      const before = runs().length;
      await waitFor("the run", () => runs().length > before && runs().at(-1).source.includes("play.decimal"));
      await sleep(250);
      const after = { line: line(0, 2), cursor: ta.selectionStart === ta.value.indexOf("play.decimal") + 12, open: isOpen(), aria: aria(ta), asks: asks().length };
      document.execCommand("undo");
      after.undone = line(0, 2);
      return after;`);
    assert.deepEqual(accepted, {
      line: "    play.decimal",
      cursor: true,
      open: false,
      aria: { role: "combobox", expanded: "false", controls: null, active: null },
      asks: 1,
      undone: "    play.ci",
    });
    assert.equal(moved.active, "nomi-complete-option-1");

    // Tab accepts.
    await run(`at(0, 2, ${JSON.stringify(single)});`);
    await type("play.s");
    await run(`await waitFor("the list", isOpen);`);
    assert.deepEqual(await run(`return labels();`), ["show", "square"]);
    await press("Tab");
    assert.deepEqual(await run(`return { line: line(0, 2), open: isOpen() };`), { line: "    play.show", open: false });

    // Moving the cursor within the word filters again; moving it out closes.
    await run(`at(0, 2, ${JSON.stringify(single)});`);
    await type("play.ci");
    await run(`await waitFor("the list", isOpen);`);
    await press("ArrowLeft");
    assert.deepEqual(await run(`await sleep(20); return labels();`), ["circle", "decimal", "Picture"]);
    await press("ArrowLeft");
    await press("ArrowLeft");
    assert.equal(await run(`await sleep(20); return isOpen();`), false);

    // Esc closes the list and does nothing else; a second Esc leaves the
    // editor, as it does with no list.
    await run(`at(0, 2, ${JSON.stringify(single)});`);
    await type("play.");
    await run(`await waitFor("the list", isOpen);`);
    await press("Escape");
    assert.deepEqual(await run(`return { open: isOpen(), focused: document.activeElement === editors()[0], line: line(0, 2), expanded: editors()[0].getAttribute("aria-expanded") };`), {
      open: false, focused: true, line: "    play.", expanded: "false",
    });
    await press("Escape");
    assert.equal(await run(`return document.activeElement.classList.contains("nomi-main");`), true, "the second Esc leaves the editor");

    // With the list closed, Tab indents and Enter makes a new line.
    await run(`at(0, 2, ${JSON.stringify(single)});`);
    const asksBefore = await run(`return asks().length;`);
    await press("Tab");
    await press("Enter");
    assert.deepEqual(await run(`await sleep(250); return { lines: [line(0, 2), line(0, 3)], open: isOpen(), asks: asks().length };`), {
      lines: ["        ", ""], open: false, asks: asksBefore,
    });

    // Ctrl+Space asks at once.
    await run(`at(0, 2, ${JSON.stringify(single)});`);
    await ctrlSpace();
    assert.equal(await run(`return asks().length;`), asksBefore + 1, "Ctrl+Space asks before any pause");
    assert.deepEqual(await run(`await waitFor("the list", isOpen); return labels();`), ["main", "match"]);
    await press("Escape");

    // An answer that arrives after the cursor moved is dropped.
    await run(`window.completeDelay = 300; at(0, 2, ${JSON.stringify(single)});`);
    await type("play.");
    await run(`const n = asks().length; await waitFor("the ask", () => asks().length > n);`);
    await press("ArrowLeft");
    assert.equal(await run(`const n = window.answered; await waitFor("the answer", () => window.answered > n); await sleep(50); return isOpen();`), false);
    await run(`window.completeDelay = 0;`);

    // A comment asks nothing.
    await run(`at(0, 2, ${JSON.stringify(single)});`);
    const beforeComment = await run(`return asks().length;`);
    await type("// play.");
    assert.equal(await run(`await sleep(300); return asks().length;`), beforeComment, "typing in a comment asks nothing");

    // A tab of a multi-file block asks with its own file name, over the
    // stitched tabs; the read-only tab never asks.
    await run(`at(1, 2);`);
    await type("play.");
    const tab = await run(`
      await waitFor("the list", isOpen);
      const ask = asks().at(-1);
      return { file: ask.file, line: ask.line, col: ask.col, helper: ask.source.includes("// FILE: helper.nomi\\n") };`);
    assert.deepEqual(tab, { file: "main.nomi", line: 2, col: 10, helper: true });
    await press("Escape");
    await run(`
      const button = [...document.querySelectorAll(".nomi-tab")].find((b) => b.textContent.includes("helper.nomi"));
      button.click();
      await waitFor("the helper tab", () => editors()[2].offsetParent !== null);
      at(2, 2);`);
    const beforeReadOnly = await run(`return asks().length;`);
    await type("play.");
    await ctrlSpace();
    assert.deepEqual(await run(`await sleep(300); return { asks: asks().length, open: isOpen(), line: line(2, 2) };`), {
      asks: beforeReadOnly, open: false, line: "    ",
    });

    // In the large view the list sits in its dialog, under the line, and
    // Esc closes the list, not the view.
    await run(`
      document.querySelector(".nomi-interactive .nomi-expand").click();
      await waitFor("the large view", () => document.querySelector("dialog.nomi-modal")?.open);
      at(0, 2, ${JSON.stringify(single)});`);
    await type("play.");
    const large = await run(`
      await waitFor("the list", isOpen);
      const ta = editors()[0];
      const t = ta.getBoundingClientRect();
      const r = popup().getBoundingClientRect();
      return {
        host: popup().parentElement.tagName,
        below: r.top >= t.top + parseFloat(getComputedStyle(ta).paddingTop) + 2 * parseFloat(getComputedStyle(ta).lineHeight) - 0.5,
      };`);
    assert.deepEqual(large, { host: "DIALOG", below: true });
    await press("Escape");
    assert.deepEqual(await run(`await sleep(50); return { open: isOpen(), view: document.querySelector("dialog.nomi-modal").open };`), { open: false, view: true });
    await run(`document.querySelector("dialog.nomi-modal").close(); await waitFor("the page", () => !document.querySelector(".nomi-interactive.is-modal"));`);

    // Near the viewport's bottom, the list opens above the line.
    const bottom = await run(`
      at(0, 2, ${JSON.stringify(single)});
      const ta = editors()[0];
      const g = parseFloat(getComputedStyle(ta).lineHeight);
      const r = ta.getBoundingClientRect();
      return Math.ceil(r.top + parseFloat(getComputedStyle(ta).paddingTop) + 2 * g + 20);`);
    await page.send("Emulation.setDeviceMetricsOverride", { width: 1200, height: bottom, deviceScaleFactor: 1, mobile: false });
    await run(`at(0, 2); await sleep(100);`);
    await ctrlSpace();
    const flipped = await run(`
      await waitFor("the list", isOpen);
      const ta = editors()[0];
      const lineTop = ta.getBoundingClientRect().top + parseFloat(getComputedStyle(ta).paddingTop) + parseFloat(getComputedStyle(ta).lineHeight);
      const r = popup().getBoundingClientRect();
      return { above: r.bottom <= lineTop + 0.5, flipped: popup().classList.contains("is-above"), height: window.innerHeight };`);
    assert.deepEqual(flipped, { above: true, flipped: true, height: bottom });
    await page.send("Emulation.clearDeviceMetricsOverride", {});
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
