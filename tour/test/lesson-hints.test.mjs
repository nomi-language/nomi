// A lesson's hints open one at a time. A lesson with several ```nomi-hint
// fences shows "Show a hint", which opens the first; then the button under
// the hints shown reads "Show another hint" while a hint is left, and
// opens the next below them; after the last, "Show the solution" opens the
// solution. Each hint stays open. A lesson with one hint has "Show a hint"
// and then "Show the solution", as it always has. The test loads
// tour-client.mjs into headless Chrome over the DevTools protocol, on a
// page holding a lesson with three hints and one with one hint, as
// rehype-shiki.mjs writes them, with a run worker faked to answer each
// message. It needs the staged assets in public/nomi/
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

const starter = `fn double(n: Int) -> Int\n    n\nend\n\ntest "double"\n    assert double(2) == 4\nend`;
const solved = `fn double(n: Int) -> Int\n    n * 2\nend\n\ntest "double"\n    assert double(2) == 4\nend`;

const PAGE = `<!doctype html>
<html><head><meta charset="utf-8">
<script>
window.Worker = class {
  postMessage(m) {
    setTimeout(() => {
      const send = (data) => this.onmessage && this.onmessage({ data });
      if (m.op === "sem") send({ id: m.id, op: "sem", semtokens: m.files ? {} : [] });
      else if (m.op === "format") send({ id: m.id, op: "format", output: m.source, error: "" });
      else if (m.op === "hover") send({ id: m.id, op: "hover", markdown: "" });
      else if (m.op === "still" || m.op === "display" || m.op === "resize") return;
      else {
        send({ id: m.id, kind: "start" });
        send({ id: m.id, kind: "run", output: "", error: "", stage: "" });
      }
    }, 0);
  }
  terminate() {}
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
${await built([
  ...fence("nomi-run", "lesson", starter),
  ...fence("nomi-hint", "", "Look at the test."),
  ...fence("nomi-hint", "", "It wants twice n."),
  ...fence("nomi-hint", "", "Multiply n by 2."),
  ...fence("nomi-solution", "", solved),
])}
${await built([
  ...fence("nomi-run", "lesson", starter),
  ...fence("nomi-hint", "", "Multiply."),
  ...fence("nomi-solution", "", solved),
])}
</body></html>`;

// IN_PAGE answers, for the lesson i, its state: the text of each hint
// shown, in page order, the words of each button showing, whether each
// button sits right after the last hint shown (else in the lesson's bar),
// and whether its solution shows. press(i, words) presses the button that
// reads words.
const IN_PAGE = `
const waitFor = async (what, ok) => {
  for (let i = 0; i < 300; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what);
};
const widgets = () => document.querySelectorAll(".nomi-interactive:not(.nomi-solution-files)");
const lessonHints = (i) => {
  const all = [...document.querySelectorAll(".nomi-lesson-hint")];
  return i === 0 ? all.slice(0, 3) : all.slice(3);
};
const solution = (i) => document.querySelectorAll(".nomi-lesson-solution")[i];
const buttons = (i) => {
  const bar = widgets()[i].nextElementSibling;
  const row = bar.querySelector(".nomi-lesson-buttons") ?? lessonHints(i).map((h) => h.nextElementSibling).find((e) => e?.matches(".nomi-lesson-buttons"));
  return row ? [...row.querySelectorAll(".nomi-lesson-button")].filter((b) => !b.hidden) : [];
};
const state = (i) => {
  const shown = lessonHints(i).filter((h) => !h.hidden);
  const row = buttons(i)[0]?.parentElement ?? null;
  return {
    hints: shown.map((h) => h.textContent),
    buttons: buttons(i).map((b) => b.textContent),
    underHints: row !== null && shown.length > 0 && shown.at(-1).nextElementSibling === row,
    solution: !solution(i).hidden,
  };
};
const press = async (i, words) => {
  const button = buttons(i).find((b) => b.textContent === words);
  if (!button) throw new Error("no button reads " + words + ": " + JSON.stringify(state(i)));
  button.click();
  if (words === "Show the solution") await waitFor("the solution", () => !solution(i).hidden);
  return state(i);
};
`;

test("a lesson's hints open one at a time, then its solution", async (t) => {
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
    const steps = await page.evaluate(`(async () => {${IN_PAGE}
      await waitFor("the lessons", () => widgets().length === 2 && document.querySelectorAll(".nomi-lesson-bar").length === 2);
      const many = [state(0)];
      many.push(await press(0, "Show a hint"));
      many.push(await press(0, "Show another hint"));
      many.push(await press(0, "Show another hint"));
      many.push(await press(0, "Show the solution"));
      const one = [state(1)];
      one.push(await press(1, "Show a hint"));
      one.push(await press(1, "Show the solution"));
      return { many, one };
    })()`);
    const hints = ["Look at the test.", "It wants twice n.", "Multiply n by 2."];
    assert.deepEqual(steps.many, [
      { hints: [], buttons: ["Show a hint"], underHints: false, solution: false },
      { hints: hints.slice(0, 1), buttons: ["Show another hint"], underHints: true, solution: false },
      { hints: hints.slice(0, 2), buttons: ["Show another hint"], underHints: true, solution: false },
      { hints, buttons: ["Show the solution"], underHints: true, solution: false },
      { hints, buttons: [], underHints: false, solution: true },
    ], "the three hints open in order, each under the ones shown and staying open, and the solution after the last");
    assert.deepEqual(steps.one, [
      { hints: [], buttons: ["Show a hint"], underHints: false, solution: false },
      { hints: ["Multiply."], buttons: ["Show the solution"], underHints: true, solution: false },
      { hints: ["Multiply."], buttons: [], underHints: false, solution: true },
    ], "a lesson with one hint shows it, then the solution");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
