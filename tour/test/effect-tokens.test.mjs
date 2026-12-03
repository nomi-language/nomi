// A semantic token marked `effect` (cmd/nomi-wasm's semToken, from
// hoverdoc.MarkReaching) keeps its color and gets tok-effect, which the
// page draws bold; the page's static rendering (prehighlight.mjs) and its
// editors (tour-client.mjs) both draw through render.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { carryTokens, render } from "../src/lib/highlight.mjs";

test("a token that has effects keeps its class and is drawn bold", () => {
  const code = "fs.read_text(path)";
  const html = render([], [
    { line: 1, col: 1, len: 2, type: "namespace" },
    { line: 1, col: 4, len: 9, type: "function", effect: true },
    { line: 1, col: 14, len: 4, type: "parameter" },
  ], code);
  assert.equal(html, '<span class="tok-ns">fs</span>.<span class="tok-fn tok-effect">read_text</span>(<span class="tok-param">path</span>)');
});

test("the keyword of a dbg keeps the keyword class and is drawn bold", () => {
  const code = "dbg n";
  const html = render([], [
    { line: 1, col: 1, len: 3, type: "keyword", effect: true },
    { line: 1, col: 5, len: 1, type: "parameter" },
  ], code);
  assert.equal(html, '<span class="tok-kw tok-effect">dbg</span> <span class="tok-param">n</span>');
});

test("an edit carries the analyzer's tokens it does not touch", () => {
  const from = "import fs\n\nfn main()\n    fs.read(path)\nend";
  const tokens = [
    { line: 1, col: 8, len: 2, type: "namespace" },
    { line: 4, col: 5, len: 2, type: "namespace" },
    { line: 4, col: 8, len: 4, type: "function", effect: true },
    { line: 4, col: 13, len: 4, type: "parameter" },
  ];
  assert.deepEqual(carryTokens(from, from, tokens), tokens);
  // A line break typed after `fn main()` moves the tokens under it down a line.
  const lower = from.replace("fn main()\n", "fn main()\n\n");
  assert.deepEqual(carryTokens(from, lower, tokens), [tokens[0], { ...tokens[1], line: 5 }, { ...tokens[2], line: 5 }, { ...tokens[3], line: 5 }]);
  // A letter typed inside `read` drops that token and moves the one after it.
  const typed = from.replace("read", "rexad");
  assert.deepEqual(carryTokens(from, typed, tokens), [tokens[0], tokens[1], { ...tokens[3], col: 14 }]);
  // Text removed from the start moves every token back.
  const cut = from.slice("import fs\n\n".length);
  assert.deepEqual(carryTokens(from, cut, tokens), [{ ...tokens[1], line: 2 }, { ...tokens[2], line: 2 }, { ...tokens[3], line: 2 }]);
});
