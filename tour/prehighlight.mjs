// Post-build SSR highlighting: rewrite Nomi code blocks in
// the built dist/ HTML to highlighted markup, so the page arrives highlighted
// (no flash before the client enhances). Runs in plain Node — the same engine as
// the client (web-tree-sitter grammar + queries/highlights.scm + the analyzer's
// nomiSemTokens + highlight.mjs) — so it sidesteps the Vite/wasm SSR bundling
// that blocked doing this inside Astro. Invoked by `npm run build`.
//
//   node prehighlight.mjs [dist-dir]
//
// - language-nomi (static): emit the final <pre class="nomi-tour"> directly,
//   inside the chip wrapper the client's highlightStatic gives it.
// - language-nomi-run / language-nomi-test (runnable): keep <pre><code> (the
//   client still finds + turns it into the editor) but highlight inside. A
//   block of several files is the <pre> inside its static view
//   (rehype-shiki.mjs), and only the file the view shows is highlighted.
// - inline code in prose (marked data-nomi-inline by rehype-shiki.mjs): when
//   a Nomi block on the same page holds its text, it gets that text's colors
//   there, in <code class="nomi-inline">; otherwise it is left as it was.
//   On the dev server, which runs no build, tour-client.mjs's
//   colorInlineCode does the same in the browser.
import { readFileSync, writeFileSync, readdirSync, statSync } from "node:fs";
import { webcrypto } from "node:crypto";
import { gunzipSync } from "node:zlib";
import { fileURLToPath } from "node:url";
import { Parser, Language, Query } from "./public/nomi/web-tree-sitter.js";
import {
  emit,
  fileSections,
  firstFile,
  inlineClasses,
  nomiFiles,
  render,
  renderData,
  renderFiles,
  tokenBounds,
  tokenClasses,
} from "./public/nomi/highlight.mjs";

if (!globalThis.crypto) globalThis.crypto = webcrypto;
const asset = (f) => fileURLToPath(new URL(`./public/nomi/${f}`, import.meta.url));

// Semantic tokens (interpreter wasm).
await import(new URL("./public/nomi/wasm_exec.js", import.meta.url).href);
// The in-memory file system the page's worker gives Go, where a block that
// names modules is written to be analyzed and lowered, so its tokens, and
// the marks on what it reaches outside, are the ones its editor shows.
await import(new URL("./public/nomi/go-memfs.js", import.meta.url).href);
const go = new globalThis.Go();
const { instance } = await WebAssembly.instantiate(
  gunzipSync(readFileSync(asset("nomi.wasm.gz"))), // staged gzipped; see scripts/build-tour-wasm.sh
  go.importObject,
);
go.run(instance);

// Syntax (tree-sitter grammar + queries).
await Parser.init({ locateFile: () => asset("web-tree-sitter.wasm") });
const lang = await Language.load(new Uint8Array(readFileSync(asset("tree-sitter-nomi.wasm"))));
const parser = new Parser();
parser.setLanguage(lang);
const query = new Query(lang, readFileSync(asset("highlights.scm"), "utf8"));

function decode(s) {
  return s
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x([0-9a-fA-F]+);/g, (_, h) => String.fromCodePoint(parseInt(h, 16))) // e.g. Astro's &#x3C; for <
    .replace(/&#(\d+);/g, (_, d) => String.fromCodePoint(parseInt(d, 10)))
    .replace(/&amp;/g, "&"); // last, so &amp;lt; -> &lt; not <
}
// highlight renders a block, and answers its HTML and the frame lines the
// wasm answered with its tokens. A multi-file one is rendered a file at a
// time, each in its own language as its editor tab shows it (renderFiles): a
// Nomi file with the semantic tokens the editor gets for its tab, from the
// analysis of the whole block; a nomi.toml or JSON file in its colors. A
// runnable block of several files shows only the file its editor opens on
// (firstFile), as rehype-shiki.mjs's staticView laid it out; a static
// block shows every file. A ```nomi-run frame block (framed) has its frame
// lines muted, as its editor mutes them.
//
// Each Nomi file of the block, shown or not, joins sources, the page's
// files its inline code takes its colors from (inlineClasses).
function highlight(code, runnable, framed, sources) {
  const classes = (text, tokens, frameLines) => {
    const tree = parser.parse(text);
    const cls = tokenClasses(query.captures(tree.rootNode), tokens, text, framed ? { frameLines: frameLines ?? [] } : {});
    sources.push({ text, cls, bounds: tokenBounds(tree.rootNode, text.length) });
    return cls;
  };
  const sections = fileSections(code);
  if (!sections) {
    const sem = JSON.parse(globalThis.nomiSemTokens(code) || "{}");
    const frame = sem.frame ?? null;
    return { html: emit(code, classes(code, sem.tokens ?? [], frame)), frame };
  }
  const files = nomiFiles(code);
  const sem = JSON.parse(globalThis.nomiSemTokensIn(code, ...files.map((f) => f.name)) || "{}");
  const frame = sem.frame ?? {};
  const fileClasses = new Map(files.map((f) => [f.name, classes(f.text, sem.tokens?.[f.name] ?? [], frame[f.name])]));
  const shown = runnable && sections.files.length > 1 ? firstFile(sections.files) : -1;
  const html = renderFiles(sections, (name, lang, text) => {
    if (lang !== "nomi") return renderData(lang, text);
    if (fileClasses.has(name)) return emit(text, fileClasses.get(name));
    const options = framed ? { frameLines: frame[name] ?? [] } : {};
    return render(query.captures(parser.parse(text).rootNode), sem.tokens?.[name] ?? [], text, options);
  }, shown);
  return { html, frame };
}

// A block's HTML attribute that holds a ```nomi-run frame block's frame
// lines, which its editor mutes from its first paint (tour-client.mjs's
// frameSeed).
function frameAttr(frame) {
  return ` data-nomi-frame-lines="${JSON.stringify(frame).replace(/&/g, "&amp;").replace(/"/g, "&quot;")}"`;
}

// A block's recorded output follows its <code> as a hidden span, which is
// kept as it is. A runnable block of several files is a <pre> in its
// static view (rehype-shiki.mjs), whose <code> holds hidden spans: the
// block's text is the code's text without its tags.
const BLOCK = /<pre([^>]*)><code class="language-(nomi(?:-run|-test)?)"([^>]*)>([\s\S]*?)<\/code>((?:<span hidden[\s\S]*?)?)<\/pre>/g;
// Inline code in prose, which rehype-shiki.mjs marks. One whose text a
// Nomi block on the page holds (inlineClasses) is drawn in that block's
// colors, with the class nomi-inline; any other keeps its markup, without
// the mark.
const INLINE = /<code data-nomi-inline(?:="")?([^>]*)>([^<]*)<\/code>/g;
const inlineCount = { colored: 0, plain: 0 };
function processHtml(html) {
  const sources = [];
  const highlighted = html.replace(BLOCK, (_m, preAttrs, lang, codeAttrs, body, hidden) => {
    const framed = /\bdata-nomi-framed="1"/.test(preAttrs);
    const { html: hl, frame } = highlight(decode(body.replace(/<[^>]*>/g, "")).replace(/\n$/, ""), lang !== "nomi", framed, sources);
    return lang === "nomi"
      ? `<div class="nomi-chip nomi-chip-nomi"><pre class="nomi-tour nomi-code-nomi">${hl}</pre></div>`
      : `<pre${preAttrs}${framed ? frameAttr(frame) : ""}><code class="language-${lang}"${codeAttrs}>${hl}</code>${hidden}</pre>`;
  });
  return highlighted
    .replace(/<pre class="nomi-tour"([^>]*)><span class="line">/g, '<pre class="nomi-tour nomi-code-go"$1><span class="line">')
    .replace(INLINE, (_m, attrs, body) => {
      const snippet = decode(body);
      const cls = inlineClasses(snippet, sources);
      inlineCount[cls ? "colored" : "plain"]++;
      return cls ? `<code class="nomi-inline"${attrs}>${emit(snippet, cls)}</code>` : `<code${attrs}>${body}</code>`;
    });
}

function walk(dir) {
  for (const e of readdirSync(dir)) {
    const p = `${dir}/${e}`;
    if (statSync(p).isDirectory()) walk(p);
    else if (p.endsWith(".html")) {
      const html = readFileSync(p, "utf8");
      const out = processHtml(html);
      if (out !== html) writeFileSync(p, out);
    }
  }
}

const distDir = fileURLToPath(new URL(process.argv[2] || "dist", import.meta.url));
walk(distDir);
console.log(`prehighlight: done; inline code: ${inlineCount.colored} in a block's colors, ${inlineCount.plain} left plain`);
process.exit(0);
