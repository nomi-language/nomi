// A goal lesson, a ```nomi-run lesson block with no tests, shows two
// pictures, the goal and the reader's, and its Check compares the reader's
// first frame with the goal. The test loads tour-client.mjs into headless
// Chrome over the DevTools protocol, on a page holding one goal lesson as
// rehype-shiki.mjs writes it, with a run worker faked to record each
// message: a "frame" run's answer matches the goal when the source draws a
// circle of 100, and otherwise names a different size. It needs the staged
// assets in public/nomi/ (scripts/build-tour-wasm.sh) and Chrome
// (NOMI_CHROME names its binary), and skips without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { TOUR, findChrome, openPage, serve } from "./chrome.mjs";

const circle = (r) => `Circle{radius: ${r}, fill: Paint{red: 0, green: 0, blue: 0}, outline: None}`;
const program = (r) => `import play\n\nfn main()\n    play.circle(${r}) |> play.show()\nend`;

const PAGE = `<!doctype html>
<html><head><meta charset="utf-8">
<script>
window.posted = [];
window.Worker = class {
  postMessage(m) {
    window.posted.push(m);
    setTimeout(() => {
      const send = (data) => this.onmessage && this.onmessage({ data });
      if (m.op === "sem") send({ id: m.id, op: "sem", semtokens: [] });
      else if (m.op === "format") send({ id: m.id, op: "format", output: m.source, error: "" });
      else if (m.op === "hover") send({ id: m.id, op: "hover", markdown: "" });
      else if (m.op === "still" || m.op === "display" || m.op === "resize") return;
      else {
        send({ id: m.id, kind: "start" });
        send({ id: m.id, kind: "sem", semtokens: [] });
        const answer = { id: m.id, kind: "run", output: "", error: "", stage: "" };
        if (m.mode === "frame") {
          const matches = m.source.includes("circle(100)");
          answer.compared = { frame: matches ? m.goal : "${circle(30)}", matches, difference: matches ? "" : "A shape is a different size." };
        }
        send(answer);
      }
    }, 0);
  }
  terminate() {}
};
</script>
<script type="module" src="/nomi/tour-client.mjs"></script>
</head><body>
<pre class="nomi-tour" data-nomi-manual="1" data-nomi-lesson="1" data-nomi-draws="1"><code class="language-nomi-run">${program(30)}
</code><span hidden data-nomi-recorded></span><span hidden data-nomi-frame>${circle(30)}</span></pre>
<div class="nomi-lesson-hint" hidden data-nomi-hint><p>Change only the number.</p></div>
<div class="nomi-lesson-solution" hidden data-nomi-solution data-nomi-goal="${circle(100)}"><pre class="nomi-tour nomi-code-nomi"><code class="language-nomi">${program(100)}
</code></pre></div>
</body></html>`;

const IN_PAGE = `
const waitFor = async (what, ok) => {
  for (let i = 0; i < 300; i++) {
    if (ok()) return;
    await new Promise((r) => setTimeout(r, 50));
  }
  throw new Error("timed out waiting for " + what + ": " + JSON.stringify(window.posted));
};
const widget = () => document.querySelector(".nomi-interactive");
const status = () => document.querySelector(".nomi-lesson-status");
const stills = () => window.posted.filter((m) => m.op === "still").map((m) => m.frame);
const runs = () => window.posted.filter((m) => !m.op);
const check = async (code) => {
  const ta = widget().querySelector("textarea");
  if (code !== undefined) {
    ta.value = code;
    ta.dispatchEvent(new Event("input"));
  }
  const before = runs().length;
  widget().querySelector(".nomi-out-panel > .nomi-out-head > .nomi-run-button").click();
  await waitFor("the Check's answer", () => runs().length > before && status().textContent !== "");
  await new Promise((r) => setTimeout(r, 100));
  return { text: status().textContent, passed: status().classList.contains("is-passed"), run: runs().at(-1) };
};
`;

test("a goal lesson shows the goal beside the reader's picture, and Check compares them", async (t) => {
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
      await waitFor("the lesson", () => widget() && stills().length === 2);
      const pair = widget().querySelector(".nomi-goal-pair");
      return {
        titles: [...pair.querySelectorAll(".nomi-stage .nomi-out-title")].map((e) => e.textContent),
        canvases: pair.querySelectorAll("canvas.nomi-stage-canvas").length,
        runButtons: [...pair.querySelectorAll(".nomi-stage")].map((s) => s.querySelector(".nomi-run-button")?.textContent ?? null),
        stills: stills(),
        check: widget().querySelector(".nomi-out-panel > .nomi-out-head > .nomi-run-button").textContent,
        runs: runs().length,
      };
    })()`);
    assert.deepEqual(loaded, {
      titles: ["Goal", "Yours"],
      canvases: 2,
      runButtons: [null, "Run"],
      stills: [circle(100), circle(30)],
      check: "Check",
      runs: 0,
    }, "the goal and the reader's picture each draw their frame, and only the reader's has a Run button");

    const starter = await page.evaluate(`(async () => {${IN_PAGE} return check(); })()`);
    assert.equal(starter.text, "Not yet: your picture is not the same as the goal. A shape is a different size.");
    assert.equal(starter.passed, false);
    assert.equal(starter.run.mode, "frame");
    assert.equal(starter.run.goal, circle(100), "Check sends the goal with the reader's code");

    const solved = await page.evaluate(`(async () => {${IN_PAGE}
      const result = await check(${JSON.stringify(program(100))});
      return { ...result, stills: stills() };
    })()`);
    assert.equal(solved.passed, true);
    assert.match(solved.text, /^Your picture is the same as the goal\./);
    assert.equal(solved.stills.at(-1), circle(100), "Check draws the frame it compared on the reader's picture");
  } finally {
    await page?.close();
    server.close();
    rmSync(profile, { recursive: true, force: true, maxRetries: 5 });
  }
});
