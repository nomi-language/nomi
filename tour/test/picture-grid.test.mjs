// A picture's coordinate grid and pointer readout (tour-client.mjs's
// stageGrid, gridButton and pointerPlace; rehype-shiki.mjs's staticView
// draws the same grid). The grid has a line at each multiple of 100 inside
// the stage, with the origin at the center and y growing up, numbered along
// the bottom and left edges. It shows on every picture until the reader
// turns it off, and one Grid button turns it off and on for every picture
// on the page; the choice is kept in localStorage, and a page whose storage
// throws still toggles. Each picture's heading reads the point under the
// pointer while the grid shows, and nothing while the pointer is elsewhere.
// The grid takes no pointer events, so the canvas keeps the pointer. A goal
// lesson has one Grid button, the reader's picture's, and both pictures
// have the grid and the readout. A game, a block whose record says its
// program reads its input, has no grid, no Grid button and no readout,
// whatever the page's choice.
//
// The first tests read gridLines, stagePoint and the build's HTML. The last
// load tour-client.mjs into headless Chrome (chrome.mjs) with the site's
// stylesheet and a fake run worker, and skip without Chrome or the staged
// public/nomi/.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { gridLines, stagePoint } from "../src/lib/highlight.mjs";
import { TOUR, built, fence, findChrome, openPage, serve } from "./chrome.mjs";

test("the grid's lines fall at the stage's multiples of 100", () => {
  assert.deepEqual(gridLines([400, 300]), [
    { axis: "x", value: -100, at: 25 },
    { axis: "x", value: 0, at: 50 },
    { axis: "x", value: 100, at: 75 },
    { axis: "y", value: -100, at: 83.333 },
    { axis: "y", value: 0, at: 50 },
    { axis: "y", value: 100, at: 16.667 },
  ]);
  // A stage whose edge is not a multiple of 100 has a line at each one
  // inside it.
  assert.deepEqual(
    gridLines([640, 480]).map((l) => `${l.axis}${l.value}@${l.at}`),
    ["x-300@3.125", "x-200@18.75", "x-100@34.375", "x0@50", "x100@65.625", "x200@81.25", "x300@96.875", "y-200@91.667", "y-100@70.833", "y0@50", "y100@29.167", "y200@8.333"],
  );
  assert.deepEqual(stagePoint([400, 300], 0.8, 230 / 300), [120, -80]);
  assert.deepEqual(stagePoint([400, 300], 0.5, 0.5), [0, 0]);
  assert.deepEqual(stagePoint([400, 300], 0, 0), [-200, 150]);
  assert.deepEqual(stagePoint([400, 300], 0.4999, 0.5001), [0, 0], "a point that rounds to 0 reads 0, not -0");
});

const toml = '[package]\nname = "picture"\nentry_points = ["main"]\n\n[dependencies]\nplay = { dir = "tour_packages/play" }';
const program = (body) => `import play\n\nfn main()\n    ${body} |> play.show()\nend`;
const twoFiles = (body) => `// FILE: main.nomi\n${program(body)}\n\n// FILE: nomi.toml\n${toml}`;
const circle = (r) => `Circle{radius: ${r}.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}`;
const frame = (r) => `first frame:\nStage{width: 400, height: 300}\n${circle(r)}`;
// An animation's record, and a game's: an animation whose program reads
// its input.
const later = (r) => `${frame(r)}\nlater frame:\nStage{width: 400, height: 300}\n${circle(r)}`;
const gameFrame = (r) => `${later(r)}\nreads input`;

test("the static view draws the grid and a pressed Grid button", async () => {
  const draws = await built(fence("nomi-run", "", twoFiles("play.circle(60)"), frame(60)));
  assert.match(
    draws,
    /<div class="nomi-out-head" data-pagefind-ignore=""><span class="nomi-out-title">Picture<\/span><span class="nomi-grid-button">Grid<\/span><span class="nomi-stage-where"><\/span><\/div>/,
  );
  assert.match(
    draws,
    /<div class="nomi-stage-grid" style="--stage-width:400;--stage-height:300" aria-hidden="true" data-pagefind-ignore=""><span class="nomi-grid-x" style="left:25%">-100<\/span><span class="nomi-grid-x is-origin" style="left:50%">0<\/span><span class="nomi-grid-x" style="left:75%">100<\/span><span class="nomi-grid-y" style="top:83.333%">-100<\/span><span class="nomi-grid-y is-origin" style="top:50%">0<\/span><span class="nomi-grid-y" style="top:16.667%">100<\/span><\/div>/,
  );
  // A goal lesson's one Grid button is the reader's picture's; both
  // pictures have the grid.
  const lesson = await built([
    ...fence("nomi-run", "lesson", twoFiles("play.circle(30)"), frame(30)),
    ...fence("nomi-solution", "", twoFiles("play.circle(100)"), frame(100)),
  ]);
  assert.equal(lesson.match(/class="nomi-grid-button"/g).length, 1);
  assert.equal(lesson.match(/class="nomi-stage-grid"/g).length, 2);
  assert.match(lesson, /Goal<\/span><span class="nomi-stage-where"><\/span><\/div>/);
  assert.match(lesson, /Yours<\/span><span class="nomi-grid-button">Grid<\/span><span class="nomi-stage-where"><\/span>/);
});

test("the static view of a game has no grid and its time control is the button alone", async () => {
  const game = await built(fence("nomi-run", "", twoFiles("play.circle(60)"), gameFrame(60)));
  assert.match(game, /data-nomi-reads-input="1"/);
  assert.match(game, /data-nomi-animates="1"/);
  assert.doesNotMatch(game, /class="nomi-grid-button"|class="nomi-stage-where"|class="nomi-stage-grid"/);
  assert.match(game, /<div class="nomi-out-head" data-pagefind-ignore=""><span class="nomi-out-title">Picture<\/span><\/div>/);
  assert.match(game, /<span class="nomi-hold-button is-held">Play<\/span><input [^>]*class="nomi-stage-time"[^>]* hidden><span class="nomi-stage-tick" hidden>tick 0<\/span>/);
  // The frame the page draws holds no line of the record's section.
  const [, shown] = game.match(/<span hidden data-nomi-frame="" data-pagefind-ignore="">([^<]*)<\/span>/);
  assert.equal(shown, `Stage{width: 400, height: 300}\n${circle(60)}`);
  // An animation without the mark keeps its grid, Grid button, readout
  // and slider.
  const animation = await built(fence("nomi-run", "", twoFiles("play.circle(60)"), later(60)));
  assert.doesNotMatch(animation, /data-nomi-reads-input/);
  assert.match(animation, /class="nomi-grid-button"/);
  assert.match(animation, /class="nomi-stage-grid"/);
  assert.match(animation, /<span class="nomi-stage-tick">tick 0<\/span>/);
});

// The page: a still picture, a goal lesson whose goal stands still, a
// block of several files that draws, then a game, each opened as its
// editor; with ?storage=throw a localStorage whose every call throws.
const still = `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    picture.circle(10) |> canvas.show()\nend`;
const stillFrame = `first frame:\nStage{width: 400, height: 300}\n${circle(10)}`;
const PAGE = async () => `<!doctype html>
<html data-theme="light"><head><meta charset="utf-8">
<link rel="stylesheet" href="/tour.css">
<script>
if (new URLSearchParams(location.search).get("storage") === "throw") {
  Object.defineProperty(window, "localStorage", { get() { throw new Error("no storage"); }, configurable: true });
}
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
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body><main style="max-width: 46rem; margin: 0 auto">
${await built([
  ...fence("nomi-run", "", still, stillFrame),
  ...fence("nomi-run", "lesson", still, stillFrame),
  ...fence("nomi-solution", "", still, stillFrame),
  ...fence("nomi-run", "", twoFiles("play.circle(60)"), frame(60)),
  ...fence("nomi-run", "", still, `${stillFrame}\nreads input`),
])}
</main></body></html>`;

// STATE answers, once every block is an editor, each picture's title,
// whether its grid shows (null for a picture with none), whether it has a
// Grid button and a readout, and each Grid button's aria-pressed and what
// the page keeps.
const STATE = `(async () => {
  for (let i = 0; document.querySelectorAll(".nomi-stage canvas").length < 5 || document.querySelector(".is-static"); i++) {
    if (i === 300) throw new Error("the pictures did not open");
    window.scrollTo(0, (i % 10) * 300);
    await new Promise((r) => setTimeout(r, 50));
  }
  window.scrollTo(0, 0);
  let kept = "unavailable";
  try { kept = localStorage.getItem("nomi-grid"); } catch {}
  return {
    pictures: [...document.querySelectorAll(".nomi-stage")].map((s) => {
      const grid = s.querySelector(".nomi-stage-grid");
      return {
        title: s.querySelector(".nomi-out-title").textContent,
        grid: grid ? getComputedStyle(grid).display !== "none" : null,
        button: !!s.querySelector("button.nomi-grid-button"),
        readout: !!s.querySelector(".nomi-stage-where"),
      };
    }),
    pressed: [...document.querySelectorAll("button.nomi-grid-button")].map((b) => b.getAttribute("aria-pressed")),
    kept,
  };
})()`;

const ON = [
  { title: "Picture", grid: true, button: true, readout: true },
  { title: "Goal", grid: true, button: false, readout: true },
  { title: "Yours", grid: true, button: true, readout: true },
  { title: "Picture", grid: true, button: true, readout: true },
  // The game has no grid, Grid button or readout, whatever the choice.
  { title: "Picture", grid: null, button: false, readout: false },
];
const OFF = ON.map((p) => ({ ...p, grid: p.grid === null ? null : false }));

async function withPage(t, query, fn) {
  const chrome = findChrome();
  if (!chrome) return t.skip("no Chrome; NOMI_CHROME names its binary");
  if (!existsSync(join(TOUR, "public/nomi/web-tree-sitter.js"))) {
    return t.skip("public/nomi/ is not staged; run scripts/build-tour-wasm.sh");
  }
  const server = await serve(await PAGE());
  const profile = mkdtempSync(join(tmpdir(), "nomi-tour-grid-"));
  let page = null;
  try {
    page = await openPage(chrome, `http://127.0.0.1:${server.address().port}/${query}`, profile);
    await fn(page);
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
}

const reload = async (page) => {
  await page.evaluate(`window.beforeReload = true; location.reload()`);
  for (let i = 0; (await page.evaluate(`!window.beforeReload && document.readyState === "complete"`).catch(() => false)) !== true; i++) {
    if (i === 200) throw new Error("the page did not reload");
    await new Promise((r) => setTimeout(r, 50));
  }
};

test("one Grid button shows and hides the grid on every picture, and the page keeps the choice", async (t) => {
  await withPage(t, "", async (page) => {
    assert.deepEqual(await page.evaluate(STATE), { pictures: ON, pressed: ["true", "true", "true"], kept: null }, "the grid is on at first, on every picture");
    await page.evaluate(`document.querySelectorAll("button.nomi-grid-button")[1].click()`);
    assert.deepEqual(await page.evaluate(STATE), { pictures: OFF, pressed: ["false", "false", "false"], kept: "off" }, "a goal lesson's Grid button turns the grid off on every picture");
    await reload(page);
    assert.deepEqual(await page.evaluate(STATE), { pictures: OFF, pressed: ["false", "false", "false"], kept: "off" }, "the page keeps the grid off");
    await page.evaluate(`document.querySelector("button.nomi-grid-button").click()`);
    assert.deepEqual(await page.evaluate(STATE), { pictures: ON, pressed: ["true", "true", "true"], kept: null }, "the button turns it on again everywhere");
  });
});

test("a page whose storage throws shows the grid and toggles it", async (t) => {
  await withPage(t, "?storage=throw", async (page) => {
    assert.deepEqual(await page.evaluate(STATE), { pictures: ON, pressed: ["true", "true", "true"], kept: "unavailable" });
    await page.evaluate(`document.querySelector("button.nomi-grid-button").click()`);
    assert.deepEqual(await page.evaluate(STATE), { pictures: OFF, pressed: ["false", "false", "false"], kept: "unavailable" });
  });
});

test("the grid's lines sit at their places and the readout names the point under the pointer", async (t) => {
  await withPage(t, "", async (page) => {
    await page.evaluate(STATE);
    // Where each line of the first picture's grid sits, as a fraction of
    // the canvas's drawing from its left or top edge, with its number.
    const lines = await page.evaluate(`(() => {
      const c = document.querySelector(".nomi-stage canvas");
      const box = c.getBoundingClientRect();
      const [left, top] = [box.left + c.clientLeft, box.top + c.clientTop];
      return [...c.parentElement.querySelectorAll(".nomi-stage-grid > span")].map((s) => {
        const r = s.getBoundingClientRect();
        const x = s.classList.contains("nomi-grid-x");
        return [x ? "x" : "y", s.textContent, Math.round((100 * (x ? r.left - left : r.top - top)) / (x ? c.clientWidth : c.clientHeight))];
      });
    })()`);
    assert.deepEqual(lines, [["x", "-100", 25], ["x", "0", 50], ["x", "100", 75], ["y", "-100", 83], ["y", "0", 50], ["y", "100", 17]], "the line for x = 100 sits three quarters of the way across");

    // A point of a picture, at a fraction of its canvas's drawing: the
    // point on the page, and the element there.
    const point = (picture, left, top) =>
      page.evaluate(`(() => {
        const c = document.querySelectorAll(".nomi-stage canvas")[${picture}];
        const box = c.getBoundingClientRect();
        const x = box.left + c.clientLeft + ${left} * c.clientWidth;
        const y = box.top + c.clientTop + ${top} * c.clientHeight;
        return { x, y, canvas: document.elementFromPoint(x, y) === c };
      })()`);
    const readouts = () => page.evaluate(`[...document.querySelectorAll(".nomi-stage-where")].map((w) => w.textContent)`);
    const move = (x, y) => page.send("Input.dispatchMouseEvent", { type: "mouseMoved", x, y });

    const over = await point(0, 0.8, 230 / 300);
    assert.equal(over.canvas, true, "the grid leaves the pointer to the canvas");
    const height = await page.evaluate(`document.documentElement.scrollHeight`);
    await move(over.x, over.y);
    assert.deepEqual(await readouts(), ["x 120, y -80", "", "", ""]);
    assert.equal(await page.evaluate(`document.documentElement.scrollHeight`), height, "the readout moves nothing");
    // The goal's picture reads its own point.
    const goal = await point(1, 0.25, 0.25);
    await move(goal.x, goal.y);
    assert.deepEqual(await readouts(), ["", "x -100, y 75", "", ""]);
    await move(2, 2);
    assert.deepEqual(await readouts(), ["", "", "", ""], "the readout is empty while the pointer is off the pictures");
  });
});
