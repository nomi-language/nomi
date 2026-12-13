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
// - language-nomi-run also has the analyzer's answer for it staged, the JSON
//   nomiSemTokens or nomiSemTokensIn answered for what its editor asks about
//   before the reader edits it (highlight.mjs's semRequest), in
//   nomi/sem/<hash>.json, the hash the first 16 hex digits of the SHA-256 of
//   the source asked about. Its <pre> names the hash (data-nomi-sem), and
//   the editor takes its tokens and frame lines from that file until the
//   reader changes the block (tour-client.mjs's requestSem), so a page that
//   is only read never loads the compiler.
import { mkdirSync, readFileSync, writeFileSync, readdirSync, statSync } from "node:fs";
import { createHash, webcrypto } from "node:crypto";
import { gunzipSync } from "node:zlib";
import { fileURLToPath, pathToFileURL } from "node:url";
import { Parser, Language, Query } from "./public/nomi/web-tree-sitter.js";
import { fileLanguage, fileSections, firstFile, render, renderData, renderFiles, semRequest } from "./src/lib/highlight.mjs";

if (!globalThis.crypto) globalThis.crypto = webcrypto;
const asset = (f) => fileURLToPath(new URL(`./public/nomi/${f}`, import.meta.url));

function decode(s) {
  return s
    .replace(/&lt;/g, "<")
    .replace(/&gt;/g, ">")
    .replace(/&quot;/g, '"')
    .replace(/&#x([0-9a-fA-F]+);/g, (_, h) => String.fromCodePoint(parseInt(h, 16))) // e.g. Astro's &#x3C; for <
    .replace(/&#(\d+);/g, (_, d) => String.fromCodePoint(parseInt(d, 10)))
    .replace(/&amp;/g, "&"); // last, so &amp;lt; -> &lt; not <
}

// A block's recorded output follows its <code> as a hidden span, which is
// kept as it is. A runnable block of several files is a <pre> in its
// static view (rehype-shiki.mjs), whose <code> holds hidden spans: the
// block's text is the code's text without its tags.
const BLOCK = /<pre([^>]*)><code class="language-(nomi(?:-run|-test)?)"([^>]*)>([\s\S]*?)<\/code>((?:<span hidden[\s\S]*?)?)<\/pre>/g;

// prehighlighter loads the analyzer (the staged nomi.wasm.gz, with the
// in-memory file system the page's worker gives Go, so a block that names
// modules is analyzed as its editor's is) and the grammar, and answers
// processHtml(html, stage): html with its Nomi blocks highlighted, each
// ```nomi-run block's analyzer answer handed to stage(hash, answer).
export async function prehighlighter() {
  await import(new URL("./public/nomi/wasm_exec.js", import.meta.url).href);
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

  // highlight renders a block, and answers its HTML and the analyzer's
  // answer for what its editor asks about (semRequest), the JSON the wasm
  // answered. A multi-file one is rendered a file at a time, each in its
  // own language as its editor tab shows it (renderFiles): a Nomi file with
  // the semantic tokens the editor gets for its tab, from the analysis of
  // the whole block; a nomi.toml or JSON file in its colors. A runnable
  // block of several files shows only the file its editor opens on
  // (firstFile), as rehype-shiki.mjs's staticView laid it out; a static
  // block shows every file. A ```nomi-run frame block (framed) has its
  // frame lines muted, as its editor mutes them.
  const highlight = (code, runnable, framed) => {
    const { source, files } = semRequest(code);
    const answer = (files ? globalThis.nomiSemTokensIn(source, ...files) : globalThis.nomiSemTokens(source)) || "{}";
    const sem = JSON.parse(answer);
    if (!files) {
      const captures = query.captures(parser.parse(code).rootNode);
      return { html: render(captures, sem.tokens ?? [], code, framed ? { frameLines: sem.frame ?? [] } : {}), source, answer };
    }
    const sections = fileSections(code);
    const frame = sem.frame ?? {};
    const shown = runnable ? firstFile(sections.files) : -1;
    const html = renderFiles(sections, (name, lang, text) => {
      if (lang !== "nomi") return renderData(lang, text);
      const options = framed ? { frameLines: frame[name] ?? [] } : {};
      return render(query.captures(parser.parse(text).rootNode), sem.tokens?.[name] ?? [], text, options);
    }, shown);
    return { html, source, answer };
  };

  return (html, stage) => {
    const highlighted = html.replace(BLOCK, (_m, preAttrs, lang, codeAttrs, body, hidden) => {
      const framed = /\bdata-nomi-framed="1"/.test(preAttrs);
      const { html: hl, source, answer } = highlight(decode(body.replace(/<[^>]*>/g, "")).replace(/\n+$/, ""), lang !== "nomi", framed);
      if (lang === "nomi") return `<div class="nomi-chip nomi-chip-nomi"><pre class="nomi-tour nomi-code-nomi">${hl}</pre></div>`;
      let stamp = "";
      if (lang === "nomi-run") {
        const hash = createHash("sha256").update(source).digest("hex").slice(0, 16);
        stage(hash, answer);
        stamp = ` data-nomi-sem="${hash}"`;
      }
      return `<pre${preAttrs}${stamp}><code class="language-${lang}"${codeAttrs}>${hl}</code>${hidden}</pre>`;
    });
    return highlighted.replace(
      /<pre class="nomi-tour"([^>]*)><span class="line">/g,
      '<pre class="nomi-tour nomi-code-go"$1><span class="line">',
    );
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const distDir = fileURLToPath(new URL(process.argv[2] || "dist", import.meta.url));
  const semDir = `${distDir}/nomi/sem`;
  mkdirSync(semDir, { recursive: true });
  const processHtml = await prehighlighter();
  let staged = 0;
  const stage = (hash, answer) => {
    writeFileSync(`${semDir}/${hash}.json`, answer);
    staged++;
  };
  const walk = (dir) => {
    for (const e of readdirSync(dir)) {
      const p = `${dir}/${e}`;
      if (statSync(p).isDirectory()) walk(p);
      else if (p.endsWith(".html")) {
        const html = readFileSync(p, "utf8");
        const out = processHtml(html, stage);
        if (out !== html) writeFileSync(p, out);
      }
    }
  };
  walk(distDir);
  console.log(`prehighlight: done, ${staged} analyzer answers staged in ${semDir}`);
  process.exit(0);
}
