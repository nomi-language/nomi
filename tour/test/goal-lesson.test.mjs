// A goal lesson, a ```nomi-run lesson block with no tests, shows two
// pictures, the goal and the reader's, and has one button: the Run on the
// reader's picture, which runs the program there and compares its first
// frame with the goal. A goal that moves also has a later frame, which the
// run sends with the goal, and its one button is the Play of the time
// control under the two pictures, which plays the solution on the goal's
// picture beside the reader's. A lesson with tests keeps its Check. A lesson of several
// files (`// FILE:` sections) is wired as one of one file, and its
// solution shows as tabs. The test loads tour-client.mjs into headless
// Chrome over the DevTools protocol, on a page holding a goal lesson of one
// file, a lesson with tests, a goal lesson of two files and a goal lesson
// whose goal moves, as rehype-shiki.mjs writes them (the last two written
// by it), with a run worker faked to record each message: a drawing run
// with a goal answers a comparison. With no later frame it matches when
// the source draws a circle of 100, and otherwise names a different size.
// With one it matches when the source moves two units a tick, says the
// picture starts right and then differs when it moves another way, and
// that it stops when it draws once. It needs the staged assets in
// public/nomi/ (scripts/build-tour-wasm.sh) and Chrome (NOMI_CHROME names
// its binary), and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TOUR, built, fence, findChrome, openPage, serve } from "./chrome.mjs";

const circle = (r) => `Circle{radius: ${r}.0, fill: Some(Paint{red: 0, green: 0, blue: 0}), outline: None}`;
const program = (r) => `import play\n\nfn main()\n    play.circle(${r}) |> play.show()\nend`;
const project = (r) =>
  `// FILE: main.nomi\n${program(r)}\n\n// FILE: nomi.toml\n[package]\nname = "picture"\nentry_points = ["main"]\n\n[dependencies]\nplay = { dir = "tour_packages/play" }`;
const tested = `fn double(n: Int) -> Int\n    n\nend\n\ntest "double"\n    assert double(2) == 4\nend`;
// A circle that moves speed units a tick from x -100, one shown once at
// -100, and the frame of the circle at x.
const slide = (speed) =>
  `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    canvas.animate(fn tick -> picture.circle(10) |> picture.move(Int.to_float(tick) * ${speed} - 100, 0))\nend`;
const once = `import\n    std::canvas\n    std::picture\nend\n\nfn main()\n    picture.circle(10) |> picture.move(-100, 0) |> canvas.show()\nend`;
const at = (x) => `Save\nMove{x: ${x}.0, y: 0.0}\n${circle(10)}\nRestore`;

const goalLesson = (code, solution, goal, frame) => `<pre class="nomi-tour" data-nomi-manual="1" data-nomi-lesson="1" data-nomi-draws="1"><code class="language-nomi-run">${code}
</code><span hidden data-nomi-recorded></span><span hidden data-nomi-frame>${frame}</span></pre>
<div class="nomi-lesson-hint" hidden data-nomi-hint><p>Change only the number.</p></div>
<div class="nomi-lesson-solution" hidden data-nomi-solution data-nomi-goal="${goal}"><pre class="nomi-tour nomi-code-nomi"><code class="language-nomi">${solution}
</code></pre></div>`;

const PAGE = `<!doctype html>
<html><head><meta charset="utf-8">
<script>
window.posted = [];
window.Worker = class {
  postMessage(m) {
    window.posted.push(m);
    setTimeout(() => {
      const send = (data) => this.onmessage && this.onmessage({ data });
      if (m.op === "sem") send({ id: m.id, op: "sem", semtokens: m.files ? {} : [] });
      else if (m.op === "format") send({ id: m.id, op: "format", output: m.source, error: "" });
      else if (m.op === "hover") send({ id: m.id, op: "hover", markdown: "" });
      else if (m.op === "still" || m.op === "display" || m.op === "resize") return;
      else for (const p of m.op === "draw" ? m.pictures : [m]) {
        send({ id: p.id, kind: "start" });
        send({ id: p.id, kind: "sem", semtokens: p.files ? {} : [] });
        if (m.op === "draw") {
          send({ id: p.id, kind: "frame", tick: 0 });
          if (p.goal !== undefined && p.later !== undefined) {
            const matches = p.source.includes("tick) * 2 ");
            const difference = matches ? ""
              : p.source.includes("show()") ? "It starts right, but your picture should keep moving, and it stops."
              : "It starts right, but a moment later a shape is in a different place.";
            send({ id: p.id, kind: "compared", compared: { frame: p.goal, matches, difference, tick: 30 } });
          } else if (p.goal !== undefined) {
            const matches = p.source.includes("circle(100)");
            send({ id: p.id, kind: "compared", compared: { frame: matches ? p.goal : "${circle(30)}", matches, difference: matches ? "" : "A shape is a different size.", tick: 0 } });
          }
          send({ id: p.id, kind: "drawn" });
        }
        send({ id: p.id, kind: "run", output: "", error: "", stage: "" });
      }
    }, 0);
  }
  terminate() {}
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
${goalLesson(program(30), program(100), circle(100), circle(30))}
<pre class="nomi-tour" data-nomi-manual="1" data-nomi-lesson="1"><code class="language-nomi-run">${tested}
</code></pre>
<div class="nomi-lesson-solution" hidden data-nomi-solution><pre class="nomi-tour nomi-code-nomi"><code class="language-nomi">${tested}
</code></pre></div>
${await built([
  ...fence("nomi-run", "lesson", project(30), `first frame:\n${circle(30)}`),
  ...fence("nomi-hint", "", "Change only the number."),
  ...fence("nomi-solution", "", project(100), `first frame:\n${circle(100)}`),
])}
${await built([
  ...fence("nomi-run", "lesson", slide(0), `first frame:\n${at(-100)}`),
  ...fence("nomi-solution", "", slide(2), `first frame:\n${at(-100)}\nlater frame:\n${at(-40)}`),
])}
</body></html>`;

const IN_PAGE = `
const waitFor = async (what, ok) => {
  for (let i = 0; i < 300; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what + ": " + JSON.stringify(window.posted.map((m) => ({ ...m, canvas: undefined }))));
};
const widgets = () => document.querySelectorAll(".nomi-interactive:not(.nomi-solution-files)");
const bar = (i) => widgets()[i].nextElementSibling;
const status = (i) => bar(i).querySelector(".nomi-lesson-status");
const stills = () => window.posted.filter((m) => m.op === "still").map((m) => m.frame);
// A drawing run is its first picture's, with the picture beside it as
// beside.
const picture = (p) => ({ ...p, canvas: undefined });
const runs = () => window.posted.filter((m) => !m.op || m.op === "draw")
  .map((m) => m.op === "draw" ? { op: "draw", ...picture(m.pictures[0]), beside: m.pictures[1] && picture(m.pictures[1]) } : picture(m));
// The button that runs a lesson's picture: its Run, or for a goal that
// moves the Play of the pair's time control.
const yours = (i) =>
  widgets()[i].querySelector(".nomi-goal-pair .nomi-stage:last-child .nomi-run-button") ??
  widgets()[i].querySelector(".nomi-goal-pair + .nomi-stage-control .nomi-hold-button");
const run = async (i, code) => {
  const ta = widgets()[i].querySelector("textarea");
  if (code !== undefined) {
    ta.value = code;
    ta.dispatchEvent(new Event("input"));
  }
  const before = runs().length;
  const said = status(i).textContent;
  yours(i).click();
  await waitFor("the run's answer", () => runs().length > before && status(i).textContent !== said && ["Run", "Play"].includes(yours(i).textContent));
  await new Promise((r) => setTimeout(r, 100));
  return { text: status(i).textContent, passed: status(i).classList.contains("is-passed"), run: runs().at(-1) };
};
`;

test("a goal lesson's one button is Run, which shows the reader's picture and compares it with the goal", async (t) => {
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
      await waitFor("the lessons", () => widgets().length === 4 && stills().length === 6);
      const lesson = (w) => {
        const pair = w.querySelector(".nomi-goal-pair");
        return {
          titles: [...pair.querySelectorAll(".nomi-stage .nomi-out-title")].map((e) => e.textContent),
          canvases: pair.querySelectorAll("canvas.nomi-stage-canvas").length,
          runButtons: [...pair.querySelectorAll(".nomi-stage")].map((s) => s.querySelector(".nomi-run-button")?.textContent ?? null),
          buttons: [...w.querySelectorAll(".nomi-run-button")].map((b) => b.textContent),
          note: w.querySelector(".nomi-out-panel > .nomi-out-head .nomi-out-note").textContent,
          control: w.querySelector(".nomi-goal-pair + .nomi-stage-control .nomi-hold-button")?.textContent ?? null,
        };
      };
      const formatter = widgets()[0].querySelector(".nomi-bar .nomi-formatting");
      return {
        one: lesson(widgets()[0]),
        two: { ...lesson(widgets()[2]), tabs: [...widgets()[2].querySelectorAll(".nomi-tab")].map((b) => b.textContent) },
        moving: lesson(widgets()[3]),
        stills: stills(),
        format: {
          tag: formatter.tagName,
          type: formatter.type,
          name: formatter.getAttribute("aria-label"),
          title: formatter.title,
          text: formatter.textContent,
          icon: formatter.querySelectorAll("svg").length,
        },
        testLessonButtons: [...widgets()[1].querySelectorAll(".nomi-run-button")].map((b) => b.textContent),
        runs: runs().length,
      };
    })()`);
    const goalLessonShown = {
      titles: ["Goal", "Yours"],
      canvases: 2,
      runButtons: [null, "Run"],
      buttons: ["Run"],
      note: "Press Run to compare your picture with the goal.",
      control: null,
    };
    assert.deepEqual(loaded, {
      one: goalLessonShown,
      two: { ...goalLessonShown, tabs: ["main.nomi", "nomi.toml"] },
      moving: { ...goalLessonShown, runButtons: [null, null], buttons: [], note: "Press Play to compare your picture with the goal.", control: "Play" },
      stills: [circle(100), circle(30), circle(100), circle(30), at(-100), at(-100)],
      format: { tag: "BUTTON", type: "button", name: "Format the code (Shift+Alt+F)", title: "Format the code (Shift+Alt+F)", text: "", icon: 1 },
      testLessonButtons: ["Check"],
      runs: 0,
    }, "each goal lesson's pictures draw their frames and its reader's Run is its one button, a moving goal's the Play under both; Format is an icon button, and a lesson with tests keeps Check");

    for (const [i, starterCode, solvedCode] of [[0, program(30), program(100)], [2, project(30), program(100)]]) {
      const starter = await page.evaluate(`(async () => {${IN_PAGE} return run(${i}); })()`);
      assert.equal(starter.text, "Not yet: your picture is not the same as the goal. A shape is a different size.", `lesson ${i}: the starter`);
      assert.equal(starter.passed, false);
      assert.equal(starter.run.op, "draw", "Run runs the program on the reader's picture");
      assert.equal(starter.run.source, starterCode);
      assert.equal(starter.run.goal, circle(100), "Run sends the goal with the reader's code");
      assert.equal(starter.run.later, undefined, "a goal that stands still has no later frame");

      const solved = await page.evaluate(`(async () => {${IN_PAGE} return run(${i}, ${JSON.stringify(solvedCode)}); })()`);
      assert.equal(solved.passed, true, `lesson ${i}: the solution`);
      assert.match(solved.text, /^Your picture is the same as the goal\./);
      assert.equal(solved.run.op, "draw");
    }

    // A goal that moves: Play sends both of its frames, and the lesson bar
    // passes a picture that moves as the goal does, and says when one
    // starts right and then differs, or stops. The same Play plays the
    // solution on the goal's picture beside the reader's program, compared
    // with nothing, and the solution's code stays hidden.
    for (const [code, passed, text] of [
      [undefined, false, "Not yet: your picture is not the same as the goal. It starts right, but a moment later a shape is in a different place."],
      [once, false, "Not yet: your picture is not the same as the goal. It starts right, but your picture should keep moving, and it stops."],
      [slide(2), true, "Your picture is the same as the goal."],
    ]) {
      const got = await page.evaluate(`(async () => {${IN_PAGE} return run(3${code === undefined ? "" : ", " + JSON.stringify(code)}); })()`);
      assert.equal(got.text, text, `the moving goal's lesson, ${code ?? "its starter"}`);
      assert.equal(got.passed, passed);
      assert.equal(got.run.op, "draw");
      assert.equal(got.run.goal, at(-100), "Play sends the goal's first frame");
      assert.equal(got.run.later, at(-40), "and its later frame");
      assert.equal(got.run.beside?.source, slide(2), "and runs the solution beside it");
      assert.equal(got.run.beside?.goal, undefined, "with nothing to compare");
    }
    const hidden = await page.evaluate(`document.querySelectorAll(".nomi-lesson-solution")[3].hidden`);
    assert.equal(hidden, true, "the solution stays hidden");

    // The two-file lesson ran its tabs stitched, and its solution shows as
    // tabs like the lesson's own.
    const solution = await page.evaluate(`(async () => {${IN_PAGE}
      const files = runs().filter((m) => m.files).at(-1).files;
      const buttons = [...bar(2).querySelectorAll(".nomi-lesson-button")];
      buttons.find((b) => b.textContent === "Show a hint").click();
      buttons.find((b) => b.textContent === "Show the solution").click();
      const shown = () => document.querySelectorAll(".nomi-lesson-solution")[2];
      await waitFor("the solution's tabs", () => !shown().hidden && shown().querySelector(".nomi-tab"));
      const panes = [...shown().querySelectorAll(".nomi-editor")];
      return {
        files,
        tabs: [...shown().querySelectorAll(".nomi-tab")].map((b) => b.textContent),
        shown: panes.filter((p) => !p.hidden).map((p) => p.textContent),
        label: shown().querySelector(".nomi-solution-label").textContent,
      };
    })()`);
    assert.deepEqual(solution, {
      files: ["main.nomi"],
      tabs: ["main.nomi", "nomi.toml"],
      shown: [program(100)],
      label: "Solution",
    });
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
