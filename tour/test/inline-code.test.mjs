// Inline code in a page's prose (a backtick span) is drawn in the colors
// its text has in a Nomi block on the same page. rehype-shiki.mjs marks
// the spans in prose, outside every pre and heading, and prehighlight.mjs
// colors each with highlight.mjs's inlineClasses over the page's Nomi files.
//
// The first tests build a block's classes from captures written here. The
// ones that parse with the grammar need the staged assets in public/nomi/
// (scripts/build-tour-wasm.sh), and skip without them.
//
//   npm --prefix tour test
import { test } from "node:test";
import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { emit, inlineClasses, tokenBounds, tokenClasses } from "../src/lib/highlight.mjs";
import rehypeShiki from "../src/lib/rehype-shiki.mjs";

// A tree whose leaves are the given ranges of code, as tree-sitter's nodes
// answer them.
const leaf = (startIndex, endIndex) => ({ startIndex, endIndex, childCount: 0 });
const tree = (...ranges) => {
  const children = ranges.map(([s, e]) => leaf(s, e));
  return { childCount: children.length, child: (i) => children[i] };
};
// A capture of code's range [s, e) by name, as a query answers it.
const cap = (name, s, e) => ({ name, node: { startIndex: s, endIndex: e } });

// `play.circle(60) |> play.show()` as one file of a block: its leaves and
// the captures that color it.
const PIPE = "play.circle(60)\n    |> play.show()";
const pipeSource = (options = {}) => {
  const ranges = [[0, 4], [4, 5], [5, 11], [11, 12], [12, 14], [14, 15], [20, 22], [23, 27], [27, 28], [28, 32], [32, 33], [33, 34]];
  const captures = [cap("function.call", 5, 11), cap("number", 12, 14), cap("function.call", 28, 32)];
  const semTokens = [
    { line: 1, col: 1, len: 4, type: "namespace" },
    { line: 2, col: 8, len: 4, type: "namespace" },
  ];
  return { text: PIPE, cls: tokenClasses(captures, semTokens, PIPE, options), bounds: tokenBounds(tree(...ranges), PIPE.length) };
};

test("a snippet a block holds takes that block's classes", () => {
  const cls = inlineClasses("play.circle(60)", [pipeSource()]);
  assert.equal(
    emit("play.circle(60)", cls),
    '<span class="tok-ns">play</span>.<span class="tok-fn">circle</span>(<span class="tok-num">60</span>)',
  );
  assert.equal(emit(".circle", inlineClasses(".circle", [pipeSource()])), '.<span class="tok-fn">circle</span>');
  assert.equal(emit("(60)", inlineClasses("(60)", [pipeSource()])), '(<span class="tok-num">60</span>)');
});

test("a space in the snippet matches a line break and its indentation", () => {
  const snippet = "play.circle(60) |> play.show()";
  assert.equal(
    emit(snippet, inlineClasses(snippet, [pipeSource()])),
    '<span class="tok-ns">play</span>.<span class="tok-fn">circle</span>(<span class="tok-num">60</span>) |&gt; <span class="tok-ns">play</span>.<span class="tok-fn">show</span>()',
  );
  assert.equal(inlineClasses("play.circle(60)  |> play.show()", [pipeSource()]), null, "two spaces are not a line break");
});

test("a match that splits a token is refused", () => {
  assert.equal(inlineClasses("la", [pipeSource()]), null, "`la` is inside `play`");
  assert.equal(inlineClasses("circle(6", [pipeSource()]), null, "`6` is inside `60`");
  assert.equal(inlineClasses("ircle", [pipeSource()]), null);
});

test("the first block in page order that holds the snippet gives its classes", () => {
  const text = "play";
  const other = { text, cls: tokenClasses([cap("type", 0, 4)], [], text), bounds: tokenBounds(tree([0, 4]), 4) };
  assert.equal(emit("play", inlineClasses("play", [other, pipeSource()])), '<span class="tok-type">play</span>');
  assert.equal(emit("play", inlineClasses("play", [pipeSource(), other])), '<span class="tok-ns">play</span>');
  // A block holding the text only inside a token is passed over.
  const word = "display";
  const inside = { text: word, cls: tokenClasses([cap("function", 0, 7)], [], word), bounds: tokenBounds(tree([0, 7]), 7) };
  assert.equal(emit("play", inlineClasses("play", [inside, pipeSource()])), '<span class="tok-ns">play</span>');
});

test("a frame block's muting is not carried over", () => {
  const framed = pipeSource({ frameLines: [1] });
  assert.ok(framed.cls[0].includes("nomi-frame"), "the block itself is muted");
  assert.equal(
    emit("play.circle(60)", inlineClasses("play.circle(60)", [framed])),
    '<span class="tok-ns">play</span>.<span class="tok-fn">circle</span>(<span class="tok-num">60</span>)',
  );
  assert.equal(emit("play", inlineClasses("play", [framed])), '<span class="tok-ns">play</span>');
});

test("a number no block holds is a number on a page with a block", () => {
  assert.equal(emit("120", inlineClasses("120", [pipeSource()])), '<span class="tok-num">120</span>');
  assert.equal(emit("-0.5", inlineClasses("-0.5", [pipeSource()])), '<span class="tok-num">-0.5</span>');
  assert.equal(inlineClasses("120", []), null, "a page with no Nomi block");
  assert.equal(inlineClasses("120px", [pipeSource()]), null);
  assert.equal(inlineClasses("1.2.3", [pipeSource()]), null);
});

test("a snippet no block holds is left alone", () => {
  for (const snippet of ["nomi.toml", ".Ornge", "main.nomi", "nomi run main.nomi", "", " "]) {
    assert.equal(inlineClasses(snippet, [pipeSource()]), null, snippet);
  }
});

test("the build marks inline code in prose, and none in a heading or a block", async () => {
  const el = (tagName, children, properties = {}) => ({ type: "element", tagName, properties, children });
  const txt = (value) => ({ type: "text", value });
  const page = {
    type: "root",
    children: [
      el("h2", [txt("The "), el("code", [txt("play")])]),
      el("p", [txt("Call "), el("code", [txt("play.show()")]), txt(" or "), el("a", [el("code", [txt("play")])], { href: "#x" })]),
      el("pre", [el("code", [txt("fn main()\nend\n")], { className: ["language-nomi"] })]),
      el("pre", [el("code", [txt("$ nomi run\n")], { className: ["language-console"] })]),
    ],
  };
  await rehypeShiki()(page);
  const marked = [];
  const walk = (node) => {
    if (node.tagName === "code" && "dataNomiInline" in (node.properties || {})) marked.push(node.children[0].value);
    for (const c of node.children || []) walk(c);
  };
  walk(page);
  assert.deepEqual(marked, ["play.show()", "play"]);
});

// The grammar, as prehighlight.mjs parses with it.
const asset = (f) => fileURLToPath(new URL(`../public/nomi/${f}`, import.meta.url));
const staged = ["web-tree-sitter.js", "web-tree-sitter.wasm", "tree-sitter-nomi.wasm", "highlights.scm"].every((f) => existsSync(asset(f)));

test("over the grammar, the page's block colors its snippets and leaves the rest", { skip: !staged && "no staged assets in public/nomi" }, async () => {
  const { Parser, Language, Query } = await import(new URL("../public/nomi/web-tree-sitter.js", import.meta.url).href);
  await Parser.init({ locateFile: () => asset("web-tree-sitter.wasm") });
  const lang = await Language.load(new Uint8Array(readFileSync(asset("tree-sitter-nomi.wasm"))));
  const parser = new Parser();
  parser.setLanguage(lang);
  const query = new Query(lang, readFileSync(asset("highlights.scm"), "utf8"));
  const source = (text) => {
    const t = parser.parse(text);
    return { text, cls: tokenClasses(query.captures(t.rootNode), [], text), bounds: tokenBounds(t.rootNode, text.length) };
  };
  const page = [
    source('import play\n\n// Draw with play.\nfn main()\n    play.circle(40)\n        |> play.fill(.Yellow)\n        |> play.show()\nend'),
  ];
  const colored = (s) => {
    const cls = inlineClasses(s, page);
    return cls && emit(s, cls);
  };
  assert.equal(colored("play.circle(40) |> play.fill(.Yellow)"), emit("play.circle(40) |> play.fill(.Yellow)", inlineClasses("play.circle(40) |> play.fill(.Yellow)", [source("play.circle(40) |> play.fill(.Yellow)")])));
  assert.match(colored("play.circle(40)"), /<span class="tok-fn">circle<\/span>/);
  assert.match(colored("(40)"), /<span class="tok-num">40<\/span>/);
  assert.equal(colored("la"), null, "`la` is inside `play`");
  assert.equal(colored("Draw with"), null, "a comment's words are one token");
  for (const s of ["nomi.toml", ".Ornge", "main.nomi", "play.rectangle(160, 100)"]) assert.equal(colored(s), null, s);
});
