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
// - A program the page can draw before the reader edits it, a ```nomi-run
//   block that draws or a goal lesson's solution whose goal moves (each
//   marked data-nomi-draws by rehype-shiki.mjs), also has its image staged:
//   what the staged wasm's nomiBuildPicture answers for the source the page
//   sends to draw (stagedPicture's format), in nomi/image/<hash>.gz, the
//   hash as for nomi/sem, named on its <pre> by data-nomi-image. The worker
//   hands that image to the drawing runner while the source is the one
//   hashed (run-worker.js's stagePictures), so pressing Play on a program
//   the reader has not changed never loads the compiler either. A program
//   that does not build, or that uses std::compiler, has none.
import { mkdirSync, readFileSync, writeFileSync, readdirSync, statSync } from "node:fs";
import { dirname } from "node:path";
import { createHash, webcrypto } from "node:crypto";
import { gunzipSync, gzipSync } from "node:zlib";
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

// hashOf names what the build stages for source: the first 16 hex digits
// of its SHA-256.
const hashOf = (source) => createHash("sha256").update(source).digest("hex").slice(0, 16);

// stagedPicture is what the drawing runner runs source from, as the
// compiler's nomiBuildPicture answers it, gzipped: a 4-byte little-endian
// length, that many bytes of JSON { dir, tests, image, files }, image the
// image's length and files [path, length] pairs, and then the image's
// bytes and each file's in that order. run-worker.js's readPicture reads
// it. null for a program that does not build to an image.
function stagedPicture(source) {
  const built = globalThis.nomiBuildPicture(source);
  if (!built?.image) return null;
  globalThis.nomiPictureEnd(built.key); // the compiler keeps nothing for it
  const files = Object.entries(built.files ?? {});
  const head = Buffer.from(
    JSON.stringify({ dir: built.dir, tests: !!built.tests, image: built.image.length, files: files.map(([path, data]) => [path, data.length]) }),
  );
  const size = Buffer.alloc(4);
  size.writeUInt32LE(head.length);
  return gzipSync(Buffer.concat([size, head, built.image, ...files.map(([, data]) => data)]), { level: 9 });
}

// prehighlighter loads the analyzer (the staged nomi.wasm.gz, with the
// in-memory file system the page's worker gives Go, so a block that names
// modules is analyzed as its editor's is) and the grammar, and answers
// processHtml(html, stage): html with its Nomi blocks highlighted, and
// what it stages handed to stage(path, contents), path under nomi/: each
// ```nomi-run block's analyzer answer (sem/<hash>.json) and each image of
// a program the page draws (image/<hash>.gz).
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

  // picture stages the image of drawn, the source the page sends to draw,
  // and answers the attribute that names it, or "" for none.
  const picture = (drawn, stage) => {
    const staged = stagedPicture(drawn);
    if (!staged) return "";
    const hash = hashOf(drawn);
    stage(`image/${hash}.gz`, staged);
    return ` data-nomi-image="${hash}"`;
  };

  return (html, stage) => {
    const highlighted = html.replace(BLOCK, (_m, preAttrs, lang, codeAttrs, body, hidden) => {
      const framed = /\bdata-nomi-framed="1"/.test(preAttrs);
      const draws = /\bdata-nomi-draws="1"/.test(preAttrs);
      const { html: hl, source, answer } = highlight(decode(body.replace(/<[^>]*>/g, "")).replace(/\n+$/, ""), lang !== "nomi", framed);
      if (lang === "nomi") {
        // A goal's solution: the page draws the text it reads from the
        // block (tour-client.mjs's lessonOf).
        const stamp = draws ? picture(decode(hl.replace(/<[^>]*>/g, "")).replace(/\n+$/, ""), stage) : "";
        return `<div class="nomi-chip nomi-chip-nomi"><pre class="nomi-tour nomi-code-nomi"${stamp}>${hl}</pre></div>`;
      }
      let stamp = "";
      if (lang === "nomi-run") {
        const hash = hashOf(source);
        stage(`sem/${hash}.json`, answer);
        stamp = ` data-nomi-sem="${hash}"`;
        // A block draws the source its editor asks about.
        if (draws) stamp += picture(source, stage);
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
  const started = Date.now();
  const distDir = fileURLToPath(new URL(process.argv[2] || "dist", import.meta.url));
  const processHtml = await prehighlighter();
  const staged = { sem: 0, image: 0 };
  let imageBytes = 0;
  let largest = { path: "", size: 0 };
  const stage = (path, contents) => {
    const file = `${distDir}/nomi/${path}`;
    mkdirSync(dirname(file), { recursive: true });
    writeFileSync(file, contents);
    const kind = path.slice(0, path.indexOf("/"));
    staged[kind]++;
    if (kind !== "image") return;
    imageBytes += contents.length;
    if (contents.length > largest.size) largest = { path, size: contents.length };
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
  const kb = (n) => `${Math.round(n / 1024)} KB`;
  console.log(
    `prehighlight: done in ${((Date.now() - started) / 1000).toFixed(1)} s, ${staged.sem} analyzer answers and ${staged.image} images ` +
      `(${kb(imageBytes)}, the largest ${largest.path} at ${kb(largest.size)}) staged in ${distDir}/nomi`,
  );
  process.exit(0);
}
