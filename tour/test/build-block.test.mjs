// A ```nomi-run build block is the program a chapter's steps change, and
// each `<!-- edit here -->` line after it, before the next build block, is
// a step's place. The build puts the block in a div.nomi-edit-place and
// makes each marker an empty one, all named by the block's number on the
// page, each with a row for the program's tabs, hidden (rehype-shiki.mjs's
// editPlace). The first test holds the build's HTML to that, for a block of
// one file and one of several, and leaves a marker no build block comes
// before as it was, and the block's code in the page. The second loads
// tour-client.mjs into headless Chrome, with a run worker faked to record
// each message and to hold a drawing run until the test ends it: the block
// starts collapsed where it was written, its header "Your program so far",
// with its row and its picture's Play, and no editor or recorded output; a run's
// output shows, and Play
// runs the program as written; a press on its row opens the editor there.
// Every place but the one holding the block open shows its button, and a
// button moves the block's widget, the same nodes, to its
// place, with what the reader typed, the cursor, a run in flight and its
// canvas, which keeps drawing there (read back from a screenshot of its
// pixel), and leaves a button where the widget was. The widget comes into
// view with its editor focused, and its picture, which the reader scrolled
// out of sight to reach the button, goes on. A block not enhanced yet is
// enhanced and then moved, and a page of two build blocks moves only the
// one whose button was pressed. It needs the staged assets in public/nomi/
// (scripts/build-tour-wasm.sh) and Chrome (NOMI_CHROME names its binary),
// and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { inflateSync } from "node:zlib";
import { TOUR, built, fence, findChrome, openPage, serve } from "./chrome.mjs";

const still = `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    picture.circle(40) |> canvas.show()\nend`;
const stillFrame = `ok a recorded test\nfirst frame:\nStage{width: 400, height: 300}\nCircle{radius: 40.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}`;
const twoFiles = `// FILE: main.nomi\nfn main()\n    dbg 1\nend\n\n// FILE: nomi.toml\n[package]\nname = "two"\nentry_points = ["main"]`;
const twoRecord = "dbg line 2: 1 = 1";

const para = (value) => ({ type: "element", tagName: "p", properties: {}, children: [{ type: "text", value }] });
const marker = { type: "comment", value: " edit here " };
const rawMarker = { type: "raw", value: "<!-- edit here -->" };
const spacer = { type: "element", tagName: "div", properties: { style: "height: 3000px" }, children: [] };

const BUTTON = '<div class="nomi-edit-head" hidden data-pagefind-ignore="">Your program</div><div class="nomi-edit-here" hidden data-pagefind-ignore=""><span class="nomi-edit-file"></span></div>';

test("a build block and each marker after it are its places, each with a hidden header and row of tabs", async () => {
  const html = await built([
    marker,
    ...fence("nomi-run", "build", still, stillFrame),
    para("Make the circle bigger."),
    marker,
    para("Paint it."),
    rawMarker,
    ...fence("nomi-run", "build", twoFiles, twoRecord),
    rawMarker,
  ]);
  const places = [...html.matchAll(/<div class="nomi-edit-place" data-nomi-build="(\d)">(<pre|<div class="nomi-edit-head"|<div)/g)].map((m) => `${m[1]}${m[2]}`);
  assert.deepEqual(places, ["1<pre", '1<div class="nomi-edit-head"', '1<div class="nomi-edit-head"', "2<div", '2<div class="nomi-edit-head"'], "each block's places, the block in its first");
  assert.ok(html.startsWith("<!-- edit here -->"), "a marker with no build block above it stays as it was");
  assert.match(html, new RegExp(`<div class="nomi-edit-place" data-nomi-build="1"><pre class="nomi-code-nomi nomi-tour" data-nomi-draws="1">[\\s\\S]*</pre>${BUTTON}</div>`), "the one-file block in its place, its button after it");
  assert.match(html, new RegExp(`<div class="nomi-edit-place" data-nomi-build="2"><div class="nomi-interactive nomi-multifile is-static">[\\s\\S]*</div>${BUTTON}</div>`), "the block of several files, its static view in its place");
  // The built page marks the recorded output, so a collapsed block has it put
  // away before the editor is there (tour.css, .is-recorded).
  assert.match(html, /<div class="nomi-out-panel is-recorded[ "]/);
  assert.equal(html.split(`<div class="nomi-edit-place" data-nomi-build="1">${BUTTON}</div>`).length, 3, "two empty places for the first block");
  assert.equal(html.split(`<div class="nomi-edit-place" data-nomi-build="2">${BUTTON}</div>`).length, 2, "one empty place for the second");
  assert.match(html, /<\/div>\n?<!-- expect\nok a recorded test\nfirst frame:/, "the expect comment stays after the place");
  // The client collapses the block; the build leaves its code in the page.
  assert.match(html, /data-nomi-build="1"><pre[^>]*><code[^>]*>[\s\S]*picture\.circle\(40\)/, "the one-file block's code is in the page");
  assert.match(html, /data-nomi-build="2"><div class="nomi-interactive[^"]*"><div class="nomi-main">[\s\S]*dbg 1/, "the block of several files has its code in the page");
  assert.doesNotMatch(html, /is-held/, "no place is marked as holding the block");
});

const PAGE = `<!doctype html>
<html><head><meta charset="utf-8">
<link rel="stylesheet" href="/tour.css">
<script>
window.posted = [];
window.drawCanvases = [];
window.Worker = class {
  constructor() {
    window.worker = this;
    this.drawing = new Set();
  }
  postMessage(m) {
    if (m.op === "draw") for (const p of m.pictures) window.drawCanvases.push(p.canvas);
    window.posted.push(m.op === "draw" ? { ...m, pictures: m.pictures.map((p) => ({ ...p, canvas: undefined })) } : { ...m, canvas: undefined });
    setTimeout(() => {
      const send = (data) => this.onmessage && this.onmessage({ data });
      if (m.op === "sem") send({ id: m.id, op: "sem", semtokens: [] });
      else if (m.op === "draw") {
        for (const p of m.pictures) {
          this.drawing.add(p.id);
          send({ id: p.id, kind: "start" });
          send({ id: p.id, kind: "sem", semtokens: [] });
          send({ id: p.id, kind: "frame", tick: 0 });
        }
      }
    }, 0);
  }
  terminate() {}
};
// finish ends every drawing run, as its program returning would, with
// output.
window.finish = (output) => {
  for (const id of window.worker.drawing) {
    window.worker.onmessage({ data: { id, kind: "drawn" } });
    window.worker.onmessage({ data: { id, kind: "run", output, error: "", stage: "" } });
  }
  window.worker.drawing.clear();
};
// paint fills the canvas the last drawing run was handed with color.
window.paint = async (color) => {
  const ctx = window.drawCanvases.at(-1).getContext("2d");
  ctx.fillStyle = color;
  ctx.fillRect(0, 0, 100000, 100000);
  for (let i = 0; i < 3; i++) await new Promise((r) => requestAnimationFrame(r));
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
${await built([
  ...fence("nomi-run", "build", still, stillFrame),
  para("Make the circle bigger."),
  marker,
  spacer,
  para("Paint it."),
  marker,
  spacer,
  spacer,
  ...fence("nomi-run", "build", twoFiles, twoRecord),
  para("Print two."),
  marker,
  spacer,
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
const buttons = (id) => places(id).map((p) => !p.querySelector(":scope > .nomi-edit-here").hidden);
const holders = (id) => places(id).map((p) => p.querySelectorAll(".nomi-interactive, pre").length > 0);
const head = (p) => p.querySelector(":scope > .nomi-edit-head").firstChild.nodeValue;
const shown = (el) => Boolean(el) && el.getClientRects().length > 0;
const box = (el) => {
  const r = el.getBoundingClientRect();
  // A point of the canvas between the grid's lines, which cross its middle.
  return { x: scrollX + r.left + r.width * 0.12, y: scrollY + r.top + r.height * 0.35, top: r.top, bottom: r.bottom };
};
`;

// pixel answers the color of the page's pixel at (x, y) in the document, as
// [red, green, blue], from a screenshot of that one pixel.
async function pixel(page, x, y) {
  const { data } = await page.send("Page.captureScreenshot", { format: "png", clip: { x: Math.round(x), y: Math.round(y), width: 1, height: 1, scale: 1 } });
  const png = Buffer.from(data, "base64");
  const idat = [];
  let colorType = 0;
  for (let at = 8; at < png.length; ) {
    const length = png.readUInt32BE(at);
    const type = png.toString("ascii", at + 4, at + 8);
    const body = png.subarray(at + 8, at + 8 + length);
    if (type === "IHDR") colorType = body[9];
    if (type === "IDAT") idat.push(body);
    at += 12 + length;
  }
  assert.ok(colorType === 2 || colorType === 6, `a screenshot of color type ${colorType}`);
  // One pixel: whatever its row's filter, its bytes are the pixel's.
  const row = inflateSync(Buffer.concat(idat));
  return [row[1], row[2], row[3]];
}

test("a press at a step moves the build block's widget, its edits and its run, to the step", async (t) => {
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
    // The block starts collapsed where it was written: its header, row of
    // tabs and fading lines, and under them its picture and output, with
    // no editor shown. Its picture runs the program as written.
    const collapsed = await page.evaluate(`(async () => {${IN_PAGE}
      await waitFor("the first block's editor", () => places(1)[0].querySelector("textarea"));
      const p = places(1)[0];
      const w = p.firstElementChild;
      window.shut = { widget: w, head: p.querySelector(":scope > .nomi-edit-head").getBoundingClientRect().top };
      const play = w.querySelector(".nomi-stage .nomi-run-button");
      const seen = { buttons: [buttons(1), buttons(2)], heads: places(1).map(head), held: p.classList.contains("is-held"), editor: shown(w.querySelector(".nomi-main")), play: shown(play), output: shown(w.querySelector(".nomi-out-panel")), recorded: w.querySelector(".nomi-out").textContent, recordedShown: shown(w.querySelector(".nomi-out")), second: places(2)[0].firstElementChild.className, secondEditor: shown(places(2)[0].querySelector(".nomi-main")) };
      play.click();
      await waitFor("the drawing run", () => window.drawCanvases.length === 1);
      seen.source = window.posted.find((m) => m.op === "draw").pictures[0].source;
      await waitFor("the run's start", () => window.worker.drawing.size === 1);
      window.finish("drawn collapsed");
      await waitFor("the run's output", () => w.querySelector(".nomi-out").textContent.includes("drawn collapsed"));
      seen.ranShown = shown(w.querySelector(".nomi-out"));
      return seen;
    })()`);
    assert.deepEqual(collapsed.buttons, [[true, true, true], [true, true]], "every place shows its row, the collapsed block's own too");
    assert.deepEqual(collapsed.heads, ["Your program so far", "Your program: Step 2", "Your program: Step 3"], "the collapsed block's header says so");
    assert.equal(collapsed.held, false, "no place holds the block open");
    assert.equal(collapsed.editor, false, "the editor is put away");
    assert.ok(collapsed.play && collapsed.output, "the picture's Play and its panel show");
    assert.ok(collapsed.recorded.includes("ok a recorded test"), "the panel holds the recorded output");
    assert.equal(collapsed.recordedShown, false, "collapsed, the recorded output is put away with the code");
    assert.equal(collapsed.ranShown, true, "a run's output shows, the block still collapsed");
    assert.equal(collapsed.second, "nomi-interactive nomi-multifile is-static", "the second block, out of sight, is not enhanced yet");
    assert.equal(collapsed.secondEditor, false, "and its code is put away before it is");
    assert.equal(collapsed.source, still, "Play runs the program as written");

    // A press on the collapsed block's tabs opens its editor there.
    const opened = await page.evaluate(`(async () => {${IN_PAGE}
      const p = places(1)[0];
      p.querySelector(":scope > .nomi-edit-here .nomi-edit-tab").click();
      await waitFor("the block open", () => p.classList.contains("is-held"));
      const w = p.firstElementChild;
      await waitFor("the widget open", () => w.getAnimations().length === 0);
      const ta = w.querySelector("textarea");
      return { same: w === window.shut.widget, editor: shown(w.querySelector(".nomi-main")), focused: document.activeElement === ta, buttons: [buttons(1), buttons(2)], heads: places(1).map(head), headStill: p.querySelector(":scope > .nomi-edit-head").getBoundingClientRect().top === window.shut.head };
    })()`);
    assert.ok(opened.same, "the same widget, opened where it was");
    assert.equal(opened.editor, true, "its editor shows");
    assert.ok(opened.focused, "the editor has focus");
    assert.ok(opened.headStill, "the header stays where it was");
    assert.deepEqual(opened.buttons, [[false, true, true], [true, true]], "every place but the open block's shows its button");
    assert.deepEqual(opened.heads, ["Your program: Step 1", "Your program: Step 2", "Your program: Step 3"], "the open block's header is its step's");

    // The reader types at the top of the editor and runs the picture.
    await page.evaluate(`(() => { const ta = document.querySelector('.nomi-edit-place[data-nomi-build="1"] textarea'); ta.focus(); ta.setSelectionRange(0, 0); })()`);
    await page.send("Input.insertText", { text: "// mine\n" });
    const before = await page.evaluate(`(async () => {${IN_PAGE}
      const w = places(1)[0].firstElementChild;
      window.kept = { widget: w, ta: w.querySelector("textarea"), out: w.querySelector(".nomi-out-panel") };
      w.querySelector(".nomi-stage .nomi-run-button").click();
      await waitFor("the drawing run", () => window.drawCanvases.length === 2);
      window.kept.canvas = w.querySelector("canvas");
      await window.paint("rgb(255, 0, 0)");
      return { caret: window.kept.ta.selectionStart, ...box(window.kept.canvas) };
    })()`);
    assert.equal(before.caret, "// mine\n".length, "the caret after what was typed");
    assert.deepEqual(await pixel(page, before.x, before.y), [255, 0, 0], "the run draws on its canvas");

    // The reader scrolls down to the second step, past the picture, which
    // pauses, and presses its button.
    const moved = await page.evaluate(`(async () => {${IN_PAGE}
      const button = places(1)[2].querySelector(".nomi-edit-here .nomi-edit-tab");
      button.scrollIntoView({ block: "center" });
      const calls = () => window.posted.filter((m) => m.op === "display" && (m.call === "pause" || m.call === "resume")).map((m) => m.call);
      await waitFor("the picture's pause", () => calls().at(-1) === "pause");
      button.focus();
      button.click();
      await waitFor("the move", () => places(1)[2].querySelector(".nomi-interactive"));
      await waitFor("the picture's resume", () => calls().at(-1) === "resume");
      const w = places(1)[2].firstElementChild;
      // The widget opens downward in its place; it is measured once open.
      await waitFor("the widget open", () => w.getAnimations().length === 0);
      const ta = w.querySelector("textarea");
      return {
        same: w === window.kept.widget && ta === window.kept.ta && w.querySelector("canvas") === window.kept.canvas && w.querySelector(".nomi-out-panel") === window.kept.out,
        text: ta.value.split("\\n").slice(0, 2),
        caret: ta.selectionStart,
        focused: document.activeElement === ta,
        widgets: places(1).reduce((n, p) => n + p.querySelectorAll(".nomi-interactive").length, 0),
        textareas: places(1).reduce((n, p) => n + p.querySelectorAll("textarea").length, 0),
        holders: holders(1),
        buttons: [buttons(1), buttons(2)],
        top: box(w).top,
        height: innerHeight,
        canvas: box(window.kept.canvas),
      };
    })()`);
    assert.ok(moved.same, "the same widget, editor, canvas and output panel");
    assert.deepEqual(moved.text, ["// mine", "import"], "what the reader typed");
    assert.equal(moved.caret, "// mine\n".length, "the caret where it was");
    assert.ok(moved.focused, "the editor has focus");
    assert.equal(moved.widgets, 1, "one widget for the block");
    assert.equal(moved.textareas, 1, "one editor for the block");
    assert.deepEqual(moved.holders, [false, false, true], "the step's place holds the block");
    assert.deepEqual(moved.buttons, [[true, true, false], [true, true]], "a button where the widget was, none where it is, the other block's as they were");
    // A scroll lands on a whole pixel and a place's top need not be one, so
    // a top a fraction of a pixel above the window's edge is in view.
    assert.ok(moved.top > -1 && moved.top < moved.height, `the widget's top in view (${moved.top})`);

    await page.evaluate(`window.paint("rgb(0, 255, 0)")`);
    assert.deepEqual(await pixel(page, moved.canvas.x, moved.canvas.y), [0, 255, 0], "the run draws on its canvas in its new place");
    const ended = await page.evaluate(`(async () => {${IN_PAGE}
      window.finish("drawn in its new place");
      await waitFor("the run's output", () => places(1)[2].querySelector(".nomi-out").textContent.includes("drawn in its new place"));
      return places(1)[2].querySelector(".nomi-out").textContent;
    })()`);
    assert.equal(ended, "drawn in its new place", "the run's end reaches its output panel there");

    // The second block, never enhanced, comes to its step; the first stays.
    const second = await page.evaluate(`(async () => {${IN_PAGE}
      places(2)[1].querySelector(".nomi-edit-here .nomi-edit-tab").click();
      await waitFor("the second move", () => places(2)[1].querySelector(".nomi-interactive"));
      const w = places(2)[1].firstElementChild;
      await waitFor("the widget open", () => w.getAnimations().length === 0);
      return {
        className: w.className,
        holders: [holders(1), holders(2)],
        buttons: [buttons(1), buttons(2)],
        widgets: places(2).reduce((n, p) => n + p.querySelectorAll(".nomi-interactive").length, 0),
        focused: w.contains(document.activeElement) && document.activeElement.matches("textarea"),
        top: box(w).top,
        height: innerHeight,
      };
    })()`);
    assert.equal(second.className, "nomi-interactive nomi-multifile", "the block is enhanced");
    assert.deepEqual(second.holders, [[false, false, true], [false, true]], "only the second block moved");
    assert.deepEqual(second.buttons, [[true, true, false], [true, false]], "the buttons of each block's other places");
    assert.equal(second.widgets, 1, "one widget for the second block");
    assert.ok(second.focused, "its editor has focus");
    assert.ok(second.top > -1 && second.top < second.height, `its top in view (${second.top})`);

    // And back to where it was written.
    const back = await page.evaluate(`(async () => {${IN_PAGE}
      places(1)[0].querySelector(".nomi-edit-peek").click(); // the fading lines bring it too
      await waitFor("the move back", () => places(1)[0].querySelector(".nomi-interactive"));
      return { holders: holders(1), buttons: buttons(1), heads: places(1).map(head), text: places(1)[0].querySelector("textarea").value.split("\\n")[0] };
    })()`);
    assert.deepEqual(back, { holders: [true, false, false], buttons: [false, true, true], heads: ["Your program: Step 1", "Your program: Step 2", "Your program: Step 3"], text: "// mine" }, "its own place's button brings it back, open");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
