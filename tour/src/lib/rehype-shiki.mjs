import { codeToHast } from "shiki";
import {
  DEFAULT_STAGE,
  GOAL_LABEL,
  GRID_LABEL,
  OUTPUT_LABEL,
  PICTURE_LABEL,
  PREDICT_BUTTON,
  PREDICT_PROMPT,
  YOURS_LABEL,
  fileSections,
  fileTree,
  firstFile,
  gridLines,
  isSetupFile,
  shownFile,
  stageOf,
  usesTree,
} from "./highlight.mjs";
import { playerShell } from "./sound-player.mjs";

function textContent(node) {
  if (!node) return "";
  if (node.type === "text") return node.value || "";
  if (!node.children) return "";
  return node.children.map(textContent).join("");
}

function hasClass(node, cls) {
  const props = node?.properties || {};
  const classes = props.className || props.class || [];
  return Array.isArray(classes) ? classes.includes(cls) : String(classes).split(/\s+/).includes(cls);
}

function addClass(node, cls) {
  const props = node.properties || {};
  const classes = props.className || props.class || [];
  const list = Array.isArray(classes) ? classes : String(classes).split(/\s+/).filter(Boolean);
  if (!list.includes(cls)) list.push(cls);
  node.properties = { ...props, className: list.join(" ") };
}

function setCodeLabel(pre, label) {
  addClass(pre, `nomi-code-${label.toLowerCase()}`);
}

// Static blocks Shiki highlights at build time, by fence language: the
// shiki grammar and the chip class (`nomi-code-<chip>`) each one gets.
const SHIKI_LANGS = {
  go: { lang: "go", chip: "go" },
  js: { lang: "javascript", chip: "js" },
  javascript: { lang: "javascript", chip: "js" },
  toml: { lang: "toml", chip: "toml" },
  sql: { lang: "sql", chip: "sql" },
  json: { lang: "json", chip: "json" },
  csv: { lang: "csv", chip: "csv" },
  rust: { lang: "rust", chip: "rust" },
  elixir: { lang: "elixir", chip: "elixir" },
  typescript: { lang: "typescript", chip: "ts" },
  ts: { lang: "typescript", chip: "ts" },
  python: { lang: "python", chip: "python" },
  kotlin: { lang: "kotlin", chip: "kotlin" },
  swift: { lang: "swift", chip: "swift" },
  ruby: { lang: "ruby", chip: "ruby" },
  sh: { lang: "shellscript", chip: "sh" },
  bash: { lang: "shellscript", chip: "sh" },
  shell: { lang: "shellscript", chip: "sh" },
};

async function highlight(code, { lang, chip }) {
  const root = await codeToHast(code, {
    lang,
    themes: { light: "one-light", dark: "one-dark-pro" },
  });
  const pre = root.children?.find((node) => node.type === "element" && node.tagName === "pre");
  const codeNode = pre?.children?.find((node) => node.type === "element" && node.tagName === "code");
  return {
    type: "element",
    tagName: "div",
    properties: { className: `nomi-chip nomi-chip-${chip}` },
    children: [
      {
        type: "element",
        tagName: "pre",
        properties: { className: `nomi-tour nomi-code-${chip}` },
        children: codeNode?.children || [],
      },
    ],
  };
}

// A ```console block is a terminal transcript or the compiler's output. It
// gets no chip, since output is not a language; each line is classed the way
// `nomi` colors it in a terminal: the prompt (`$ `, or PowerShell's `PS> `,
// PROMPT), `error:` and `warning:`
// labels, `help:` and `note:` labels, the `-->` location, the source gutter,
// the underline under the source, `FAIL`/`ok` result lines, and the one-line
// `file.nomi:line:column: message` form, its position dimmed and its message
// in the error color.
function span(cls, value) {
  return { type: "element", tagName: "span", properties: { className: cls }, children: [{ type: "text", value }] };
}

const PROMPT = /^(\$|PS>) /;

function consoleLine(line, severity) {
  let m;
  if (PROMPT.test(line) && (m = /^(\S+)( .*?)(\s+#.*)?$/.exec(line))) {
    const nodes = [span("con-prompt", m[1]), span("con-cmd", m[2])];
    if (m[3]) nodes.push(span("con-comment", m[3]));
    return { nodes, severity };
  }
  if ((m = /^(error|warning)(\[[^\]]*\])?(:)(.*)$/.exec(line))) {
    const cls = m[1] === "error" ? "con-error" : "con-warning";
    return { nodes: [span(cls, m[1] + (m[2] || "") + m[3]), span("con-message", m[4])], severity: cls };
  }
  // The one-line form an editor's output panel shows: `main.nomi:7:20: message`.
  if ((m = /^(\S+\.nomi:\d+:\d+:)( .*)$/.exec(line))) {
    return { nodes: [span("con-location", m[1]), span("con-error", m[2])], severity: "con-error" };
  }
  if ((m = /^(FAIL)(\b.*)$/.exec(line))) return { nodes: [span("con-error", m[1]), { type: "text", value: m[2] }], severity };
  if ((m = /^(ok)( .*)$/.exec(line))) return { nodes: [span("con-ok", m[1]), { type: "text", value: m[2] }], severity };
  if ((m = /^(\s*=?\s*)(help|note)(:)(.*)$/.exec(line))) {
    return { nodes: [{ type: "text", value: m[1] }, span("con-label", m[2] + m[3]), { type: "text", value: m[4] }], severity };
  }
  if ((m = /^(\s*-->\s.*)$/.exec(line))) return { nodes: [span("con-location", m[1])], severity };
  if ((m = /^(\s*\d*\s*\|)(\s*)([\^~-]+.*)?(.*)$/.exec(line))) {
    const nodes = [span("con-gutter", m[1])];
    if (m[3] && !/\d/.test(m[1])) {
      const under = /^[\^~-]+/.exec(m[3])[0];
      nodes.push({ type: "text", value: m[2] }, span(severity || "con-error", under), { type: "text", value: m[3].slice(under.length) + m[4] });
    } else {
      nodes.push({ type: "text", value: m[2] + (m[3] || "") + m[4] });
    }
    return { nodes, severity };
  }
  return { nodes: [{ type: "text", value: line }], severity };
}

// consoleBlock also decides what the block's copy button copies
// (copyControls in tour-client.mjs), which it carries as data-nomi-commands:
// the commands alone, each line after a prompt without it and a line after
// one that ends in `\` as written, since it continues the command. Output
// lines are left out. A block with no command, only output, carries "",
// and gets no button.
function consoleBlock(code) {
  const children = [];
  const commands = [];
  let severity = null;
  let continued = false;
  code.split("\n").forEach((line, i) => {
    if (i > 0) children.push({ type: "text", value: "\n" });
    if (continued) {
      commands.push(line);
      children.push(span("con-cmd", line));
    } else {
      const out = consoleLine(line, severity);
      severity = out.severity;
      children.push(...out.nodes);
      const prompt = PROMPT.exec(line);
      if (!prompt) return;
      commands.push(line.slice(prompt[0].length));
    }
    continued = line.endsWith("\\");
  });
  return {
    type: "element",
    tagName: "pre",
    properties: { className: "nomi-tour nomi-console", dataNomiCommands: commands.join("\n") },
    children,
  };
}

// A ```text block is plain text that is neither code nor what a terminal
// prints: a data file with no grammar here, a diagram, a rule of the
// grammar. It gets the box the other blocks get and no color.
function textBlock(code) {
  return { type: "element", tagName: "pre", properties: { className: "nomi-tour nomi-text" }, children: [{ type: "text", value: code }] };
}

// A ```tree block is a directory listing drawn with box characters. It is
// rebuilt as nested lists whose connecting lines are CSS borders: box
// characters only join at a line height of 1, which is too tight to read.
// A directory (a name ending in `/`) is bold. An entry may carry a note
// after its name (`main.nomi  # the entry`); the notes are muted and start
// in one column, set by the longest entry.
function treeBlock(code) {
  const lines = code.split("\n").filter((line) => line.trim() !== "");
  const entry = (text, depth) => {
    const m = /^(.*?)\s+#\s+(.*)$/.exec(text);
    return { name: (m ? m[1] : text).trim(), note: m ? m[2] : "", depth, children: [] };
  };
  const root = entry(lines[0], 0);
  const all = [root];
  const stack = [root];
  for (const line of lines.slice(1)) {
    const m = /^((?:[│ ] {3})*)[├└]── (.*)$/.exec(line);
    if (!m) continue;
    const depth = m[1].length / 4 + 1;
    const node = entry(m[2], depth);
    all.push(node);
    stack.length = depth;
    stack[depth - 1].children.push(node);
    stack[depth] = node;
  }
  // Where an entry's name ends, in em: each level indents 1.85em
  // (.nomi-filetree ul and li in tour.css) and the font's characters are
  // 0.6em wide.
  const end = (n) => n.depth * 1.85 + n.name.length * 0.6;
  const column = Math.max(...all.filter((n) => n.note).map(end), 0) + 1.8;
  const label = (n) => {
    const name = n.name.endsWith("/") ? span("tree-dir", n.name) : { type: "text", value: n.name };
    if (!n.note) return [name];
    const note = span("tree-note", n.note);
    note.properties.style = `margin-left:${(column - end(n)).toFixed(2)}em`;
    return [name, note];
  };
  const list = (nodes) => ({
    type: "element",
    tagName: "ul",
    properties: {},
    children: nodes.map((n) => ({
      type: "element",
      tagName: "li",
      properties: {},
      children: [...label(n), ...(n.children.length ? [list(n.children)] : [])],
    })),
  });
  return {
    type: "element",
    tagName: "div",
    properties: { className: "nomi-tour nomi-filetree" },
    children: [...label(root), list(root.children)],
  };
}

// A ```gomod block is a go.mod file: its directives are keywords, module
// paths plain, versions numbers and `//` comments muted. Shiki has no
// grammar for it, and these four kinds are all a go.mod holds.
function goModBlock(code) {
  const children = [];
  code.split("\n").forEach((line, i) => {
    if (i > 0) children.push({ type: "text", value: "\n" });
    const parts = line.split(/(\/\/.*$|\bv?\d+\.\d+(?:\.\d+)?(?:-[\w.]+)?\b|=>|^\s*(?:module|go|toolchain|require|replace|exclude|retract)\b|[()])/);
    for (const part of parts) {
      if (!part) continue;
      if (part.startsWith("//")) children.push(span("tok-comment", part));
      else if (/^\s*(module|go|toolchain|require|replace|exclude|retract)$/.test(part)) children.push(span("tok-kw", part));
      else if (/^v?\d/.test(part)) children.push(span("tok-num", part));
      else if (part === "=>" || part === "(" || part === ")") children.push(span("tree-glyph", part));
      else children.push({ type: "text", value: part });
    }
  });
  return chipped("nomi-tour nomi-code-gomod", "gomod", children);
}

function chipped(preClass, chip, children) {
  return {
    type: "element",
    tagName: "div",
    properties: { className: `nomi-chip nomi-chip-${chip}` },
    children: [{ type: "element", tagName: "pre", properties: { className: preClass }, children }],
  };
}

// recordedOutput answers the text of the hidden `<!-- expect ... -->` block
// that follows a fence (the lines between the `<!-- expect` line and the
// `-->` line, as internal/doctest reads them), or null when there is none.
// The comment reaches the tree as a comment node, or as a raw node when the
// pipeline keeps the Markdown's HTML unparsed.
const EXPECT_RAW = /^<!--[ \t]*expect[ \t]*\n([\s\S]*?)\n?[ \t]*-->$/;
const EXPECT_COMMENT = /^[ \t]*expect[ \t]*\n([\s\S]*?)\n?[ \t]*$/;
function recordedOutput(parent, index) {
  for (let i = index + 1; i < parent.children.length; i++) {
    const node = parent.children[i];
    if (node.type === "text" && !node.value.trim()) continue;
    let m = null;
    if (node.type === "comment") m = EXPECT_COMMENT.exec(node.value);
    else if (node.type === "raw") m = EXPECT_RAW.exec(node.value.trim());
    return m ? m[1] : null;
  }
  return null;
}

// What a page says after a ```nomi-run predict block, up to the next
// heading, tells the reader the answer, so holdAnswer puts those nodes in
// one div the page hides until Show me (tour.css, .nomi-predict-answer;
// holdForPrediction in tour-client.mjs shows it). The block's expect
// comment stays where it is. A block with nothing after it gets no div.
function holdAnswer(parent, index) {
  let start = index + 1;
  while (start < parent.children.length) {
    const node = parent.children[start];
    const blank = node.type === "text" && !node.value.trim();
    const expect =
      (node.type === "comment" && EXPECT_COMMENT.test(node.value)) || (node.type === "raw" && EXPECT_RAW.test(node.value.trim()));
    if (!blank && !expect) break;
    start++;
    if (expect) break;
  }
  let end = start;
  while (end < parent.children.length) {
    const node = parent.children[end];
    // Starlight wraps a heading in a div when its plugin runs first.
    if (node.type === "element" && (/^h[1-6]$/.test(node.tagName) || hasClass(node, "sl-heading-wrapper"))) break;
    end++;
  }
  const held = parent.children.slice(start, end);
  if (!held.some((node) => node.type === "element")) return;
  parent.children.splice(start, end - start, element("div", { className: ["nomi-predict-answer", "is-held"] }, held));
}

// A block that draws records its first frame after its output, under a
// line that reads FRAME_HEADING (internal/doctest's FrameHeading, which
// TestTourDoctests holds this to): the section is the last such line and
// the lines after it. A program still running at the recording screen's
// last tick, an animation, a goal lesson's goal that moves among them,
// has its frame there in the section too, under a line that reads
// LATER_FRAME_HEADING (doctest's LaterFrameHeading). A program that starts
// a sound holds, after its frames, a line that reads SOUNDS_HEADING
// (doctest's SoundsHeading) and the sounds it started, one per line, which
// the doctest compares and the page leaves out. A program that reads its
// input ends the section with a line that reads INPUT_HEADING (doctest's
// InputHeading). A block whose program hands the page one sound and draws
// nothing records instead a sound section, after a line that reads
// SOUND_HEADING (doctest's SoundHeading): the sound's length, a line that
// reads `seconds: 0.2`, and its voices, which the page leaves out, since
// the build stages the voices the program hands over (prehighlight.mjs).
// splitFrame answers the output before the section, the first frame's
// text, or null for a block that draws nothing, the later frame's text, or
// null for none, whether the program reads its input, and the sound's
// length in seconds, or null for a block that hands over no sound. No
// frame holds the sounds or that line.
const FRAME_HEADING = "first frame:";
const LATER_FRAME_HEADING = "later frame:";
const SOUNDS_HEADING = "sounds:";
const INPUT_HEADING = "reads input";
const SOUND_HEADING = "sound:";
const SECONDS = /^seconds: (\S+)$/;
function splitFrame(text) {
  const lines = text.split("\n");
  const sound = lines.lastIndexOf(SOUND_HEADING);
  if (sound >= 0) {
    const seconds = Number(SECONDS.exec(lines[sound + 1] ?? "")?.[1]);
    return { output: lines.slice(0, sound).join("\n"), frame: null, later: null, readsInput: false, seconds: Number.isFinite(seconds) ? seconds : 0 };
  }
  const at = lines.lastIndexOf(FRAME_HEADING);
  if (at < 0) return { output: text, frame: null, later: null, readsInput: false, seconds: null };
  let section = lines.slice(at + 1);
  const readsInput = section.at(-1) === INPUT_HEADING;
  if (readsInput) section = section.slice(0, -1);
  const sounds = section.indexOf(SOUNDS_HEADING);
  if (sounds >= 0) section = section.slice(0, sounds);
  const cut = section.indexOf(LATER_FRAME_HEADING);
  return {
    output: lines.slice(0, at).join("\n"),
    frame: (cut < 0 ? section : section.slice(0, cut)).join("\n"),
    later: cut < 0 ? null : section.slice(cut + 1).join("\n"),
    readsInput,
    seconds: null,
  };
}

const element = (tagName, properties, children = []) => ({ type: "element", tagName, properties, children });
const text = (value) => ({ type: "text", value });

// staticView is a ```nomi-run block of several files (sections, cut by
// fileSections) as the page shows it until its editor opens, built in the
// shape and with the classes of the editor's first view
// (enhanceMultiFile in tour-client.mjs), so the editor that replaces it
// takes the same room: a tab strip, or a file tree by usesTree, naming
// each file with the open one marked; the file the editor opens on
// (firstFile) alone, in pre, whose <code> still holds the block's whole
// text with every other line hidden (shownFile), since the editor reads
// its source from there; and the output panel, with the block's picture
// (a goal lesson's two) and its grid, an animation's time control, a
// game's picture with no grid and its control's button alone, a sound
// block's player (sound-player.mjs's playerShell, for a sound of seconds,
// the length its record names), and its recorded
// output, or a predict block's question in their place. A lesson (lesson, lessonAfter's, or null) whose
// bar will offer buttons is marked is-lesson, and tour.css keeps the bar's
// room under it. The block's data attributes and its frame move from pre
// to the view, which the editor reads them from. With no script the
// reader sees the open file and the other files' names.
function staticView(pre, code, sections, record, frame, lesson, seconds = null) {
  const goal = lesson?.goal ?? null;
  const { className, ...data } = pre.properties;
  // The view's labels are the editor's, which the site's search never
  // reads, so it reads none of them here.
  const head = (title) =>
    element("div", { className: "nomi-out-head", dataPagefindIgnore: "" }, [element("span", { className: "nomi-out-title" }, [text(title)])]);
  const shapeOf = (shown) => {
    const shape = stageOf(shown);
    return shape ? `--stage-width:${shape[0]};--stage-height:${shape[1]}` : undefined;
  };
  // A program that reads its input (data-nomi-reads-input; a goal
  // lesson's pair follows its lesson's) is played with keys.
  const keyed = data.dataNomiReadsInput === "1";
  // An animation's time control, as the editor first shows it
  // (tour-client.mjs's timeControl): Play, the slider at 0 and tick 0,
  // and for a program that reads its input Play alone, the slider and the
  // tick hidden.
  const control = (shown) =>
    element("div", { className: "nomi-stage-control", style: shapeOf(shown), dataPagefindIgnore: "" }, [
      element("span", { className: "nomi-hold-button is-held" }, [text("Play")]),
      element("input", {
        type: "range",
        className: "nomi-stage-time",
        min: "0",
        max: "1000",
        value: "0",
        disabled: true,
        ariaHidden: "true",
        tabIndex: -1,
        hidden: keyed,
      }),
      element("span", { className: "nomi-stage-tick", hidden: keyed }, [text("tick 0")]),
    ]);
  // The grid over a picture of shown's stage (tour-client.mjs's stageGrid).
  const grid = (shown) =>
    element(
      "div",
      { className: "nomi-stage-grid", style: shapeOf(shown), ariaHidden: "true", dataPagefindIgnore: "" },
      gridLines(stageOf(shown) ?? DEFAULT_STAGE).map((line) =>
        element(
          "span",
          { className: `nomi-grid-${line.axis}` + (line.value === 0 ? " is-origin" : ""), style: `${line.axis === "x" ? "left" : "top"}:${line.at}%` },
          [text(String(line.value))],
        ),
      ),
    );
  // A picture, as the editor first shows it (tour-client.mjs's
  // drawingStage): its heading with the pointer's readout, empty, and the
  // Grid button, pressed, which a goal lesson's goal (toggle false) leaves
  // to the reader's picture beside it; the canvas's place; and the grid
  // over it. A program that reads its input has no grid, so its picture
  // has no Grid button and no readout either.
  const stage = (title, shown, animates = false, toggle = true) =>
    element("div", { className: "nomi-stage" }, [
      element("div", { className: "nomi-out-head", dataPagefindIgnore: "" }, [
        element("span", { className: "nomi-out-title" }, [text(title)]),
        ...(keyed ? [] : [
          ...(toggle ? [element("span", { className: "nomi-grid-button" }, [text(GRID_LABEL)])] : []),
          element("span", { className: "nomi-stage-where" }),
        ]),
      ]),
      element("div", { className: "nomi-stage-canvas", style: shapeOf(shown) }),
      ...(keyed ? [] : [grid(shown)]),
      ...(animates ? [control(shown)] : []),
    ]);

  const predict = data.dataNomiPredict === "1";
  // A picture whose program runs on has a time control, an animation's
  // under its canvas and a moving goal lesson's under the two pictures.
  const pictures =
    seconds !== null ? [playerShell(seconds)]
    : frame === null ? []
    : goal != null ? [
        element("div", { className: "nomi-goal-pair" }, [stage(GOAL_LABEL, goal, false, false), stage(YOURS_LABEL, frame)]),
        ...(lesson.later != null ? [control(frame)] : []),
      ]
    : [stage(PICTURE_LABEL, frame, data.dataNomiAnimates === "1")];
  // The recorded output shows where the editor shows it; the editor reads
  // it from the same span.
  const out = element("pre", { className: "nomi-out" }, record === null ? [] : [element("span", { dataNomiRecorded: "" }, [text(record)])]);
  const cover = predict
    ? [element("div", { className: "nomi-predict", dataPagefindIgnore: "" }, [element("p", {}, [text(PREDICT_PROMPT)]), element("span", { className: "nomi-lesson-button" }, [text(PREDICT_BUTTON)])])]
    : [];
  // A record of no output is silent, as the editor's showOutput marks it.
  const silent = record !== null && record.trim() === "";
  // What the panel shows is the record, as the editor's showRecorded marks
  // it, so a build block collapsed where it was written has its recorded
  // output put away from the first paint, before the editor is there.
  const recorded = record !== null;
  const panel = element("div", { className: "nomi-out-panel" + (recorded ? " is-recorded" : "") + (predict ? " is-predicting" : "") + (silent ? " is-silent" : "") }, [...pictures, head(OUTPUT_LABEL), out, ...cover]);
  const frameSpan = frame === null ? [] : [element("span", { hidden: true, dataNomiFrame: "", dataPagefindIgnore: "" }, [text(frame)])];

  const files = sections.files;
  const first = firstFile(files);
  const tree = usesTree(files);
  const label = (name) => {
    const slash = name.lastIndexOf("/");
    if (slash < 0) return [text(name)];
    return [element("span", { className: "nomi-tab-dir" }, [text(name.slice(0, slash + 1))]), text(name.slice(slash + 1))];
  };
  const view = (s) => (s ? [element("span", { hidden: true }, [text(s)])] : []);
  const shown = shownFile(sections, first);
  code.children = [...view(shown.before), text(shown.text), ...view(shown.after)];
  // A frame block's pre stays marked too, and so does one that draws or
  // sounds: prehighlight.mjs mutes the frame of the file it shows, stages
  // the image of a program that draws, and the voices of one that sounds.
  pre.properties = {
    className: "nomi-tour nomi-code-nomi",
    ...(data.dataNomiFramed ? { dataNomiFramed: "1" } : {}),
    ...(data.dataNomiDraws ? { dataNomiDraws: "1" } : {}),
    ...(data.dataNomiSound ? { dataNomiSound: data.dataNomiSound } : {}),
  };

  let nav = [];
  let bar;
  if (tree) {
    const list = (node, depth) =>
      element("ul", {}, [
        ...node.dirs.map(([name, child]) =>
          element("li", {}, [
            element("span", { className: "nomi-tree-folder", style: `--depth:${depth}` }, [text(name + "/")]),
            list(child, depth + 1),
          ]),
        ),
        ...node.files.map((i) => {
          const name = files[i].name;
          const cls = "nomi-tree-file" + (isSetupFile(name) ? " is-setup" : "") + (i === first ? " is-active" : "");
          return element("li", {}, [element("span", { className: cls, style: `--depth:${depth}` }, [text(name.slice(name.lastIndexOf("/") + 1))])]);
        }),
      ]);
    nav = [element("nav", { className: "nomi-tree", ariaLabel: "Files", dataPagefindIgnore: "" }, [list(fileTree(files.map((f) => f.name)), 0)])];
    bar = [
      element("span", { className: "nomi-filemenu" }, label(files[first].name)),
      element("span", { className: "nomi-path" }, label(files[first].name)),
    ];
  } else {
    bar = [
      element(
        "div",
        { className: "nomi-tabs" },
        files.map((f, i) =>
          element("span", { className: "nomi-tab-slot" }, [element("span", { className: "nomi-tab" + (i === first ? " is-active" : "") }, label(f.name))]),
        ),
      ),
    ];
  }

  return element(
    "div",
    { ...data, className: "nomi-interactive nomi-multifile" + (tree ? " nomi-has-tree" : "") + " is-static" + (lesson?.buttons ? " is-lesson" : "") },
    [
      ...nav,
      element("div", { className: "nomi-main" }, [
        element("div", { className: "nomi-bar", dataPagefindIgnore: "" }, bar),
        element("div", { className: "nomi-editors" }, [element("div", { className: "nomi-editor" }, [pre])]),
      ]),
      panel,
      ...frameSpan,
    ],
  );
}

// lessonAfter answers what follows the lesson whose block is
// parent.children[index], before the next block, as lessonOf in
// tour-client.mjs collects it: { goal, later, buttons }, goal the
// data-nomi-goal of its ```nomi-solution (a goal lesson's goal frame) or
// null, later its data-nomi-goal-later (a goal that moves) or null, and
// buttons whether it has a hint or a solution, which its lesson bar
// offers.
function lessonAfter(parent, index) {
  const found = { goal: null, later: null, buttons: false };
  for (let j = index + 1; j < parent.children.length; j++) {
    const c = parent.children[j];
    if (c.type !== "element") continue;
    const props = c.properties || {};
    if ("dataNomiSolution" in props) {
      found.goal = props.dataNomiGoal ?? null;
      found.later = props.dataNomiGoalLater ?? null;
      found.buttons = true;
    } else if ("dataNomiHint" in props) found.buttons = true;
    else if (c.tagName === "pre" || /\bnomi-interactive\b/.test(String(props.className ?? ""))) break;
  }
  return found;
}

// A ```nomi-run build block is the program a chapter's steps change, and
// each line of its page that reads `<!-- edit here -->` (internal/doctest's
// EditHere) after it, before the next build block, is a step's place.
// editPlace is one place of the page's id-th build block: a div holding
// the block, at the block's own place, or nothing else, at a marker's, and
// a header, "Your program", and a row, both hidden, for the program's tabs
// (the client's to fill). The client shows every
// place's header, and under it the row of every place
// that does not hold the block, and moves the block's widget to the place
// whose tab the reader presses (bringBuild in tour-client.mjs). Without
// a script the block stays where it was written and no button shows.
//
// A ```nomi-step fence right after a marker, with only blank lines
// between (internal/doctest's StepLang), is the block's program after that
// step. It leaves the page's flow for the marker's place, as a hidden
// div[data-nomi-step] holding its text after the button, which the client
// offers the reader through the "Reset to this step" button there. A
// ```nomi-step fence anywhere else stays a plain code block, which the
// doctest refuses.
const EDIT_HERE = /^<!--[ \t]*edit here[ \t]*-->$/;
const EDIT_HERE_COMMENT = /^[ \t]*edit here[ \t]*$/;
const EDIT_HERE_LABEL = "Your program";
function isEditHere(node) {
  return (node.type === "comment" && EDIT_HERE_COMMENT.test(node.value)) || (node.type === "raw" && EDIT_HERE.test(node.value.trim()));
}
const editPlace = (id, block, step = []) =>
  element("div", { className: "nomi-edit-place", dataNomiBuild: String(id) }, [
    ...block,
    element("div", { className: "nomi-edit-head", hidden: true, dataPagefindIgnore: "" }, [text(EDIT_HERE_LABEL)]),
    element("div", { className: "nomi-edit-here", hidden: true, dataPagefindIgnore: "" }, [
      element("span", { className: "nomi-edit-file" }, []),
    ]),
    ...step,
  ]);
// stepAfter takes the ```nomi-step fence that follows the marker at
// parent.children[index] out of the page's flow, with the blank text
// between them, and answers the hidden element its place keeps, or none.
function stepAfter(parent, index) {
  let j = index + 1;
  while (parent.children[j]?.type === "text" && !parent.children[j].value.trim()) j++;
  const pre = parent.children[j];
  const code = pre?.type === "element" && pre.tagName === "pre" ? pre.children?.find((c) => c.type === "element" && c.tagName === "code") : null;
  if (!hasClass(code, "language-nomi-step")) return [];
  parent.children.splice(index + 1, j - index);
  return [element("div", { hidden: true, dataNomiStep: "", dataPagefindIgnore: "" }, [text(textContent(code).replace(/\n+$/, ""))])];
}

export default function rehypeShiki() {
  return async function transform(tree) {
    const edits = [];
    const recorded = [];
    const views = [];
    // The page's build blocks, each put in its place once its view is
    // built, and the number of the last one read, whose places the markers
    // after it are.
    const builds = [];
    let build = 0;
    // Whether the last ```nomi-run block was a frame lesson, whose
    // ```nomi-solution mutes its frame too.
    let framedLesson = false;

    function visit(node, parent) {
      if (!node || !node.children) return;
      for (let i = 0; i < node.children.length; i++) {
        const child = node.children[i];
        if (build > 0 && isEditHere(child)) {
          node.children[i] = editPlace(build, [], stepAfter(node, i));
          continue;
        }
        if (child?.type === "element" && child.tagName === "pre") {
          const code = child.children?.find((c) => c.type === "element" && c.tagName === "code");
          const fence = Object.keys(SHIKI_LANGS).find((name) => hasClass(code, `language-${name}`));
          if (fence) {
            edits.push({ parent: node, index: i, fence, code: textContent(code).replace(/\n+$/, "") });
          } else if (hasClass(code, "language-tree")) {
            node.children[i] = treeBlock(textContent(code).replace(/\n+$/, ""));
            continue;
          } else if (hasClass(code, "language-gomod")) {
            node.children[i] = goModBlock(textContent(code).replace(/\n+$/, ""));
            continue;
          } else if (hasClass(code, "language-console")) {
            node.children[i] = consoleBlock(textContent(code).replace(/\n+$/, ""));
            continue;
          } else if (hasClass(code, "language-text")) {
            node.children[i] = textBlock(textContent(code).replace(/\n+$/, ""));
            continue;
          } else if (hasClass(code, "language-nomi-hint")) {
            // ```nomi-hint after a ```nomi-run lesson block: one of the
            // lesson's hints, plain text the client reveals on request,
            // each in its own div, in order.
            node.children[i] = {
              type: "element",
              tagName: "div",
              properties: { className: ["nomi-lesson-hint"], hidden: true, dataNomiHint: "" },
              children: textContent(code)
                .replace(/\n+$/, "")
                .split(/\n\s*\n/)
                .map((para) => ({ type: "element", tagName: "p", properties: {}, children: [{ type: "text", value: para.replace(/\n/g, " ") }] })),
            };
            continue;
          } else if (hasClass(code, "language-nomi-bug")) {
            // ```nomi-bug after a ```nomi-run lesson block: the lesson's
            // function with a mistake planted in it, which makes the lesson
            // one where the reader writes tests. The client runs the
            // reader's tests against it, and never shows it.
            node.children[i] = {
              type: "element",
              tagName: "div",
              properties: { hidden: true, dataNomiBug: "", dataPagefindIgnore: "" },
              children: [{ type: "text", value: textContent(code).replace(/\n+$/, "") }],
            };
            continue;
          } else if (hasClass(code, "language-nomi-solution")) {
            // ```nomi-solution after a ```nomi-run lesson block: the
            // lesson's starter solved, a highlighted block the client
            // reveals once the hints have been shown.
            // The block sits in a hidden wrapper, since the client rebuilds
            // the block itself to highlight it; tour.css labels its chip
            // "Solution" by the wrapper. A goal lesson's solution records
            // its first frame, the goal, in a frame section after it, which
            // the wrapper carries as data-nomi-goal, and a goal that moves
            // its later frame, carried as data-nomi-goal-later. The page
            // plays a goal that moves on the goal's picture, so its block
            // is marked data-nomi-draws, for prehighlight.mjs to stage its
            // image.
            code.properties = { ...(code.properties || {}), className: ["language-nomi"] };
            setCodeLabel(child, "Nomi");
            if (framedLesson) child.properties = { ...(child.properties || {}), dataNomiFramed: "1" };
            const props = { className: ["nomi-lesson-solution"], hidden: true, dataNomiSolution: "" };
            const { frame: goal, later } = splitFrame(recordedOutput(node, i) ?? "");
            if (goal !== null) props.dataNomiGoal = goal;
            if (later !== null) props.dataNomiGoalLater = later;
            if (later !== null) child.properties = { ...(child.properties || {}), dataNomiDraws: "1" };
            node.children[i] = { type: "element", tagName: "div", properties: props, children: [child] };
            visit(child, node.children[i]);
            continue;
          } else if (
            hasClass(code, "language-nomi-run") &&
            String(code.data?.meta || "").split(/\s+/).includes("compile-only")
          ) {
            // ```nomi-run compile-only: the doctest compiles it, and the
            // page shows it as a plain ```nomi block, highlighted with no
            // editor, run or output, since the browser cannot run it.
            code.properties = { ...(code.properties || {}), className: ["language-nomi"] };
            setCodeLabel(child, "Nomi");
          } else if (
            hasClass(code, "language-nomi") ||
            hasClass(code, "language-nomi-run") ||
            hasClass(code, "language-nomi-test")
          ) {
            setCodeLabel(child, "Nomi");
            // A runnable block has the box of a code block until its editor
            // replaces it.
            if (!hasClass(code, "language-nomi")) addClass(child, "nomi-tour");
            // ```nomi-run error: the example fails to compile on purpose.
            // The fence's words after the language arrive as the code
            // node's meta; the client reads these attributes to show the
            // "Expected error" badge, to give a ```nomi-run manual block a
            // Run button, to show a ```nomi-run expand block's expansion as
            // its output, to hold a ```nomi-run predict block's output until
            // the reader asks for it, to make the data files a `read-only:<glob>`
            // word matches read-only, and to run a `tool:<module>/<name>`
            // word's tool before each run.
            const words = String(code.data?.meta || "").split(/\s+/);
            if (hasClass(code, "language-nomi-run")) {
              const props = { ...(child.properties || {}) };
              if (words.includes("error")) props.dataNomiExpect = "error";
              if (words.includes("manual")) props.dataNomiManual = "1";
              // ```nomi-run predict: the output panel asks the reader what
              // the block will do, and shows its record on Show me.
              if (words.includes("predict")) props.dataNomiPredict = "1";
              // ```nomi-run frame: the editor mutes the lines every program
              // has, and so does a lesson's solution.
              if (words.includes("frame")) props.dataNomiFramed = "1";
              framedLesson = words.includes("frame") && words.includes("lesson");
              // ```nomi-run lesson: a task the reader finishes. It runs only
              // on its Check button, or a goal lesson's picture's Run, as a
              // manual block runs on Run, and the client adds the hint and
              // solution that follow it.
              if (words.includes("lesson")) {
                props.dataNomiManual = "1";
                props.dataNomiLesson = "1";
              }
              const readOnly = words.filter((w) => w.startsWith("read-only:")).map((w) => w.slice("read-only:".length));
              if (readOnly.length) props.dataNomiReadOnly = readOnly.join(" ");
              // ```nomi-run tool:<module>/<name>: the tools each run runs first.
              const tools = words.filter((w) => w.startsWith("tool:")).map((w) => w.slice("tool:".length));
              if (tools.length) props.dataNomiTools = tools.join(" ");
              child.properties = props;
              // ```nomi-run build: the block goes in the first of its
              // places (editPlace).
              if (words.includes("build")) builds.push({ parent: node, index: i, id: ++build });
              // A block of several files is shown as its editor's first
              // view (staticView), built once the page's blocks are read.
              const sections = fileSections(textContent(code).replace(/\n+$/, ""));
              if (sections && sections.files.length > 1) {
                const { output, frame, later, readsInput, seconds } = words.includes("no-run")
                  ? { output: null, frame: null, later: null, readsInput: false, seconds: null }
                  : splitFrame(recordedOutput(node, i) ?? "");
                if (frame !== null) props.dataNomiDraws = "1";
                if (later !== null) props.dataNomiAnimates = "1";
                if (readsInput) props.dataNomiReadsInput = "1";
                if (seconds !== null) props.dataNomiSound = String(seconds);
                views.push({ parent: node, index: i, pre: child, code, sections, output, frame, seconds });
                if (words.includes("predict")) holdAnswer(node, i);
                continue;
              }
              // A block runs nothing when the page loads: its output panel
              // shows its expect block, which the build carries in a hidden
              // span after the code, as text (empty for a block that prints
              // nothing, which has none). A no-run block's output reads the
              // clock, so it has no record, and it runs on load. A block
              // that draws carries data-nomi-draws and its first frame's
              // text in a second span, which the client draws as its
              // picture before any run, an animation, one whose record
              // holds a later frame, carries data-nomi-animates, and a
              // program that reads its input carries data-nomi-reads-input.
              // A block whose program hands over a sound carries
              // data-nomi-sound, the sound's length in seconds, and gets a
              // sound player in place of a picture (sound-player.mjs).
              if (!words.includes("no-run")) {
                const { output, frame, later, readsInput, seconds } = splitFrame(recordedOutput(node, i) ?? "");
                if (frame !== null) props.dataNomiDraws = "1";
                if (later !== null) props.dataNomiAnimates = "1";
                if (readsInput) props.dataNomiReadsInput = "1";
                if (seconds !== null) props.dataNomiSound = String(seconds);
                recorded.push({ pre: child, text: output, frame });
              }
              if (words.includes("predict")) holdAnswer(node, i);
            }
          }
        }
        visit(child, node);
      }
    }

    visit(tree, null);
    for (const edit of edits) {
      edit.parent.children[edit.index] = await highlight(edit.code, SHIKI_LANGS[edit.fence]);
    }
    for (const { parent, index, pre, code, sections, output, frame, seconds } of views) {
      const lesson = pre.properties.dataNomiLesson === "1" ? lessonAfter(parent, index) : null;
      parent.children[index] = staticView(pre, code, sections, output, frame, lesson, seconds);
    }
    for (const { pre, text, frame } of recorded) {
      pre.children.push({
        type: "element",
        tagName: "span",
        properties: { hidden: true, dataNomiRecorded: "" },
        children: [{ type: "text", value: text }],
      });
      if (frame !== null) {
        pre.children.push({
          type: "element",
          tagName: "span",
          properties: { hidden: true, dataNomiFrame: "", dataPagefindIgnore: "" },
          children: [{ type: "text", value: frame }],
        });
      }
    }
    for (const { parent, index, id } of builds) parent.children[index] = editPlace(id, [parent.children[index]]);
  };
}
