// A semantic token marked `outside` (cmd/nomi-wasm's semToken, from
// hoverdoc.MarkReaching) keeps its colour and gets tok-outside, which the
// page underlines; the page's static rendering (prehighlight.mjs) and its
// editors (tour-client.mjs) both draw through render.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { render } from "../src/lib/highlight.mjs";

test("a token that reaches outside keeps its class and is underlined", () => {
  const code = "fs.read_text(path)";
  const html = render([], [
    { line: 1, col: 1, len: 2, type: "namespace" },
    { line: 1, col: 4, len: 9, type: "function", outside: true },
    { line: 1, col: 14, len: 4, type: "parameter" },
  ], code);
  assert.equal(html, '<span class="tok-ns">fs</span>.<span class="tok-fn tok-outside">read_text</span>(<span class="tok-param">path</span>)');
});
