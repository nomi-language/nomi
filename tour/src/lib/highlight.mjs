// Shared Nomi syntax highlighter: turns tree-sitter highlight captures into
// HTML <span>s. Platform-agnostic (no web-tree-sitter import) — the caller
// parses + queries (in Node for the static tour, in the browser for the
// editable tour examples) and passes the captures here. The grammar +
// queries/highlights.scm are the source of truth for the tour and Helix; Zed
// keeps a reverse-priority query copy for its own highlighter.

// Maps a tree-sitter capture name to a token CSS class. Dotted names fall back
// to their prefix (e.g. "function.call" -> "function"); unmapped names render
// as default foreground.
const CLASS = {
  keyword: "tok-kw",
  string: "tok-str",
  number: "tok-num",
  boolean: "tok-num",
  comment: "tok-comment",
  type: "tok-type",
  enum: "tok-type",
  constructor: "tok-fn",
  function: "tok-fn",
  "module.path_separator": "tok-type",
  module: "tok-ns",
  namespace: "tok-ns",
  "punctuation.special": "tok-special",
  property: "tok-prop",
  "variable.other.member": "tok-prop",
  "variable.parameter": "tok-param",
  // variable, operator, punctuation.* -> default foreground.
};

export function classForCapture(name) {
  let n = name;
  while (n) {
    if (CLASS[n]) return CLASS[n];
    const dot = n.lastIndexOf(".");
    if (dot < 0) break;
    n = n.slice(0, dot);
  }
  return "";
}

function escapeHtml(s) {
  return s.replace(/[&<>]/g, (c) => (c === "&" ? "&amp;" : c === "<" ? "&lt;" : "&gt;"));
}

function trailingWhitespaceChars(code) {
  const trailing = new Array(code.length).fill(false);
  let lineEnd = 0;
  while (lineEnd <= code.length) {
    const nextNewline = code.indexOf("\n", lineEnd);
    const end = nextNewline < 0 ? code.length : nextNewline;
    let i = end - 1;
    while (i >= lineEnd && (code[i] === " " || code[i] === "\t")) {
      trailing[i] = true;
      i--;
    }
    if (nextNewline < 0) break;
    lineEnd = nextNewline + 1;
  }
  return trailing;
}

function renderChar(ch, isTrailingWhitespace) {
  if (!isTrailingWhitespace) return escapeHtml(ch);
  if (ch === "\t") return '<span class="nomi-trailing-space">→</span>';
  return '<span class="nomi-trailing-space">·</span>';
}

// semClass maps an analyzer semantic-token type to a token CSS class. A
// keyword's token is the `dbg` of a `dbg`, the call that prints, which
// hoverdoc.MarkReaching gives a token so it can be marked.
const SEM_CLASS = {
  keyword: "tok-kw",
  function: "tok-fn",
  struct: "tok-type",
  enum: "tok-type",
  interface: "tok-type",
  type: "tok-type",
  enumMember: "tok-variant",
  parameter: "tok-param",
  variable: "tok-var",
  property: "tok-prop",
  module: "tok-ns",
  namespace: "tok-ns",
  comment: "tok-comment",
};

function lineStarts(src) {
  const offs = [0, 0]; // index 0 unused; index L = string index of line L start
  for (let i = 0; i < src.length; i++) if (src[i] === "\n") offs.push(i + 1);
  return offs;
}

function applyRegexLiteralOverlay(code, cls) {
  const tag = "Regex`";
  let search = 0;
  while (search < code.length) {
    const tagStart = code.indexOf(tag, search);
    if (tagStart < 0) break;
    const before = tagStart === 0 ? "" : code[tagStart - 1];
    if (/[A-Za-z0-9_]/.test(before)) {
      search = tagStart + tag.length;
      continue;
    }
    const bodyStart = tagStart + tag.length;
    const bodyEnd = code.indexOf("`", bodyStart);
    if (bodyEnd < 0) break;

    let i = bodyStart;
    while (i < bodyEnd) {
      const ch = code[i];
      if (ch === "\\") {
        cls[i] = "tok-special";
        if (i + 1 < bodyEnd) cls[i + 1] = "tok-special";
        i += 2;
        continue;
      }
      if (ch === "[") {
        cls[i] = "tok-special";
        i++;
        while (i < bodyEnd) {
          if (code[i] === "\\") {
            cls[i] = "tok-special";
            if (i + 1 < bodyEnd) cls[i + 1] = "tok-special";
            i += 2;
            continue;
          }
          cls[i] = code[i] === "]" ? "tok-special" : "tok-type";
          if (code[i] === "]") {
            i++;
            break;
          }
          i++;
        }
        continue;
      }
      if (ch === "{") {
        cls[i] = "tok-special";
        i++;
        while (i < bodyEnd && code[i] !== "}") {
          cls[i] = /[0-9]/.test(code[i]) ? "tok-num" : "tok-special";
          i++;
        }
        if (i < bodyEnd) {
          cls[i] = "tok-special";
          i++;
        }
        continue;
      }
      if ("^$.*+?|()".includes(ch)) cls[i] = "tok-special";
      i++;
    }
    search = bodyEnd + 1;
  }
}

// render produces highlighted HTML by layering, exactly as an editor does:
// tree-sitter `captures` form the base (keywords/strings/numbers/punctuation),
// then the analyzer's `semTokens` (each {line, col, len, type, effect},
// 1-based, col and len in UTF-16 code units, which is how `code` indexes)
// override identifiers (so a module reads as a module, a parameter as a
// parameter, etc.) — the same syntax-plus-semantic-tokens model Zed uses.
// A token marked `effect`, where the code has effects as its hover says,
// also gets the class tok-effect, which the page draws bold, as the
// language server's `effect` modifier is in an editor.
//
// options.frameLines, when given, lists 1-based lines of a ```nomi-run frame
// block's frame (cmd/nomi-wasm's frame lines): every character on them but
// the line break also gets the class nomi-frame, which the page draws
// muted. The layer is runs of characters, not lines, so the class is on
// each run of the line.
export function render(captures, semTokens, code, options = {}) {
  const n = code.length;
  const cls = new Array(n).fill("");
  const size = new Array(n).fill(Infinity);
  for (const cap of captures) {
    // A capture may map to "" (default foreground) — it still claims its range,
    // so a more-specific default capture (e.g. an `operator` or
    // `punctuation.special` inside a string interpolation) overrides a broader
    // colored one (the enclosing `string`), instead of inheriting its color.
    const c = classForCapture(cap.name);
    const s = cap.node.startIndex;
    const e = cap.node.endIndex;
    const sz = e - s;
    for (let i = s; i < e && i < n; i++) {
      if (sz < size[i]) {
        cls[i] = c;
        size[i] = sz;
      }
    }
  }
  applyRegexLiteralOverlay(code, cls);
  // Semantic overlay: analyzer tokens unconditionally override the base for
  // their (identifier) ranges.
  if (semTokens && semTokens.length) {
    const starts = lineStarts(code);
    for (const t of semTokens) {
      const c = SEM_CLASS[t.type];
      if (c === undefined) continue;
      const base = starts[t.line];
      if (base === undefined) continue;
      const s = base + t.col - 1;
      const k = t.effect ? c + " tok-effect" : c;
      for (let i = s; i < s + t.len && i < n; i++) cls[i] = k;
    }
  }
  if (options.frameLines?.length) {
    const starts = lineStarts(code);
    for (const line of new Set(options.frameLines)) {
      const s = starts[line];
      if (s === undefined) continue;
      for (let i = s; i < n && code[i] !== "\n"; i++) cls[i] = cls[i] ? cls[i] + " nomi-frame" : "nomi-frame";
    }
  }
  return emit(code, cls, options);
}

// emit writes code as HTML with each run of characters of one class in a
// <span> of that class, and with trailing whitespace marked when
// options.showTrailingWhitespace is set. It writes every character of code
// once, so an editor's highlight layer keeps the textarea's lines.
function emit(code, cls, options) {
  const n = code.length;
  const trailing = options.showTrailingWhitespace ? trailingWhitespaceChars(code) : null;
  let out = "";
  let i = 0;
  while (i < n) {
    const c = cls[i];
    let j = i;
    while (j < n && cls[j] === c && (!trailing || trailing[j] === trailing[i])) j++;
    const chunk = trailing
      ? code.slice(i, j).split("").map((ch, idx) => renderChar(ch, trailing[i + idx])).join("")
      : escapeHtml(code.slice(i, j));
    out += c ? `<span class="${c}">${chunk}</span>` : chunk;
    i = j;
  }
  return out;
}

// A multi-file block's `// FILE: <name>.<ext>` line, a directive on a
// line of its own, with ` (base64)` after the name for a file that is not
// text, whose section holds its bytes in base64. It is the Go side's
// virtualproject.FileMarker, which TestFileMarkersMatch holds it to.
const FILE_MARKER = /^\s*\/\/\s*FILE:\s*([A-Za-z0-9_.\-/]+\.[A-Za-z0-9]+)(\s+\(base64\))?\s*$/;

// fileSections cuts a block at its `// FILE:` lines, or answers null when
// it has none (a single-file block): `head`, the lines before the first
// marker, which no run reads, and each file's name, whether its section is
// base64, its marker line and the lines up to the next marker. The block
// is every line of these, in order, joined by line breaks.
export function fileSections(source) {
  const lines = source.split("\n");
  const head = [];
  const files = [];
  for (const line of lines) {
    const m = FILE_MARKER.exec(line);
    if (m) files.push({ name: m[1], base64: !!m[2], marker: line, lines: [] });
    else if (files.length) files[files.length - 1].lines.push(line);
    else head.push(line);
  }
  return files.length ? { head, files } : null;
}

// fileText is a section's file as its tab holds it and a run reads it:
// its lines without the blank lines that open or close it.
export function fileText(file) {
  return file.lines.join("\n").replace(/^\n+/, "").replace(/\n+$/, "");
}

// splitFiles is each file of a multi-file block, [{ name, base64, body }],
// or null for a single-file block. A base64 file's body is its section's
// base64 text.
export function splitFiles(source) {
  const sections = fileSections(source);
  return sections && sections.files.map((f) => ({ name: f.name, base64: f.base64, body: fileText(f) }));
}

// fileLanguage names the language a multi-file example's tab holds, by its
// file name: "nomi" for a Nomi source, "toml" for a manifest or phrase
// catalog, "json" for JSON data, and "text" for anything else
// (`notes.txt`, `go.mod`), shown uncolored.
export function fileLanguage(name) {
  if (name.endsWith(".nomi")) return "nomi";
  if (name.endsWith(".json")) return "json";
  return name.endsWith(".toml") ? "toml" : "text";
}

// renderData highlights a file whose language (fileLanguage) is not Nomi,
// which needs a parse the caller has: TOML and JSON in their colors,
// anything else uncolored.
export function renderData(lang, code, options = {}) {
  if (lang === "toml") return renderToml(code, options);
  if (lang === "json") return renderJson(code, options);
  return emit(code, new Array(code.length).fill(""), options);
}

// renderFiles highlights a multi-file block whole, as its editor shows each
// tab: each marker line as a Nomi comment, and each file by `file(name,
// lang, text)`, given the file as its tab holds it (fileText), with the
// blank lines around it kept. The lines before the first marker are given
// to `file` as a Nomi file named "". The page's static rendering of a
// block uses it, so the block reads before the editor opens as it does
// after.
export function renderFiles(sections, file) {
  const part = (name, lang, lines) => {
    const text = lines.join("\n");
    const core = text.replace(/^\n+/, "").replace(/\n+$/, "");
    const lead = text.length - text.replace(/^\n+/, "").length;
    return text.slice(0, lead) + file(name, lang, core) + text.slice(lead + core.length);
  };
  const out = [];
  if (sections.head.length) out.push(part("", "nomi", sections.head));
  for (const f of sections.files) {
    out.push(`<span class="tok-comment">${escapeHtml(f.marker)}</span>`);
    // A base64 section's text stays in the block, which the editor reads
    // its source from, and is not shown.
    if (f.base64) out.push(`<span hidden>${escapeHtml(f.lines.join("\n"))}</span>`);
    else if (f.lines.length) out.push(part(f.name, fileLanguage(f.name), f.lines));
  }
  return out.join("\n");
}

// renderJson colors a JSON tab: object keys, strings, and numbers and the
// literals true, false and null. Text that is not JSON keeps the colors of
// whatever parts of it read as JSON.
export function renderJson(code, options = {}) {
  const n = code.length;
  const cls = new Array(n).fill("");
  const mark = (s, e, c) => { for (let k = s; k < e && k < n; k++) cls[k] = c; };
  let i = 0;
  while (i < n) {
    const ch = code[i];
    if (ch === '"') {
      let j = i + 1;
      while (j < n && code[j] !== '"' && code[j] !== "\n") j += code[j] === "\\" ? 2 : 1;
      const e = Math.min(n, j + 1);
      let k = e;
      while (k < n && (code[k] === " " || code[k] === "\t" || code[k] === "\r" || code[k] === "\n")) k++;
      mark(i, e, code[k] === ":" ? "json-key" : "json-str");
      i = e;
      continue;
    }
    const word = /^(-?\d+(\.\d+)?([eE][+-]?\d+)?|true|false|null)\b/.exec(code.slice(i, i + 64));
    if (word && !/[A-Za-z0-9_]/.test(code[i - 1] ?? "")) {
      mark(i, i + word[0].length, "json-num");
      i += word[0].length;
      continue;
    }
    i++;
  }
  return emit(code, cls, options);
}

// renderToml highlights a TOML file (a multi-file example's `nomi.toml` or
// message catalog) in the colors the build-time Shiki pass gives a static
// ```toml block: table names, keys, strings, numbers, booleans and dates,
// and comments, with punctuation in the default color. It is a small
// scanner, not a validating parser: text it does not recognize stays the
// default color.
export function renderToml(code, options = {}) {
  const n = code.length;
  const cls = new Array(n).fill("");
  const mark = (s, e, c) => { for (let k = s; k < e && k < n; k++) cls[k] = c; };
  const BARE = /[A-Za-z0-9_\-]/;
  const VALUE = /[A-Za-z0-9_\-.:+]/;
  // A string from i (on its opening quote) answers its end, past the
  // closing quote, or the end of the line or text for one left open.
  const stringEnd = (i) => {
    const q = code[i];
    if (code.startsWith(q.repeat(3), i)) {
      const close = code.indexOf(q.repeat(3), i + 3);
      if (close < 0) return n;
      let e = close + 3;
      while (e < n && code[e] === q && e - close < 5) e++; // up to two quotes before the closing three
      return e;
    }
    let j = i + 1;
    while (j < n && code[j] !== "\n") {
      if (q === '"' && code[j] === "\\") { j += 2; continue; }
      if (code[j] === q) return j + 1;
      j++;
    }
    return j;
  };
  const nesting = []; // "{" and "[" of the inline tables and arrays open around i
  let keyPos = true; // a key may start here
  let lineStart = true; // only whitespace since the last line break
  let i = 0;
  while (i < n) {
    const ch = code[i];
    if (ch === "\n") {
      if (nesting.length === 0) keyPos = true;
      lineStart = true;
      i++;
      continue;
    }
    if (ch === " " || ch === "\t" || ch === "\r") { i++; continue; }
    if (ch === "#") {
      let e = code.indexOf("\n", i);
      if (e < 0) e = n;
      mark(i, e, "toml-comment");
      i = e;
      continue;
    }
    if (lineStart && nesting.length === 0 && ch === "[") {
      // A table header: `[name]`, `[[name]]`, `[a."b c".d]`.
      lineStart = false;
      let j = i;
      while (j < n && code[j] === "[") j++;
      while (j < n && code[j] !== "]" && code[j] !== "\n" && code[j] !== "#") {
        if (code[j] === '"' || code[j] === "'") {
          const e = stringEnd(j);
          mark(j, e, "toml-table");
          j = e;
        } else {
          if (BARE.test(code[j])) cls[j] = "toml-table";
          j++;
        }
      }
      while (j < n && code[j] === "]") j++;
      i = j;
      keyPos = false;
      continue;
    }
    lineStart = false;
    if (ch === '"' || ch === "'") {
      const e = stringEnd(i);
      mark(i, e, keyPos ? "toml-key" : "toml-str");
      i = e;
      continue;
    }
    if (keyPos && BARE.test(ch)) {
      let e = i;
      while (e < n && (BARE.test(code[e]) || code[e] === ".")) e++;
      mark(i, e, "toml-key");
      i = e;
      continue;
    }
    if (!keyPos && VALUE.test(ch)) {
      let e = i;
      while (e < n && VALUE.test(code[e])) e++;
      const word = code.slice(i, e);
      if (/^(true|false|[+-]?(inf|nan)|[+-]?[0-9][0-9A-Za-z_.:+\-]*)$/.test(word)) mark(i, e, "toml-num");
      i = e;
      continue;
    }
    switch (ch) {
      case "=":
        keyPos = false;
        break;
      case "{":
        nesting.push("{");
        keyPos = true;
        break;
      case "[":
        nesting.push("[");
        break;
      case "}":
      case "]":
        nesting.pop();
        break;
      case ",":
        keyPos = nesting[nesting.length - 1] === "{";
        break;
    }
    i++;
  }
  return emit(code, cls, options);
}
