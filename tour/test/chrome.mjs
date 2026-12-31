// Headless Chrome for the tests that load tour-client.mjs into a page:
// findChrome finds its binary (NOMI_CHROME names it), serve answers the
// test's page at / and the client's files under /nomi/ and keeps the path
// of every request it hears, and openPage drives
// a page over the DevTools protocol. serve answers /tour.css with the
// site's stylesheet, for a test that measures where the page puts things.
// fence and built write a page's blocks as the build does.
import { spawn } from "node:child_process";
import { createServer } from "node:http";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { toHtml } from "hast-util-to-html";
import rehypeShiki from "../src/lib/rehype-shiki.mjs";

export const TOUR = fileURLToPath(new URL("..", import.meta.url));

// fence is a fence as the Markdown reaches rehype: its <pre><code>, the
// words after its language as the code's meta, and its expect block, if
// any, after it.
export const fence = (lang, meta, source, expect) => [
  {
    type: "element",
    tagName: "pre",
    properties: {},
    children: [{ type: "element", tagName: "code", properties: { className: [`language-${lang}`] }, data: { meta }, children: [{ type: "text", value: source + "\n" }] }],
  },
  ...(expect === undefined ? [] : [{ type: "text", value: "\n" }, { type: "comment", value: ` expect\n${expect}\n` }]),
];

// built is the HTML rehype-shiki.mjs writes for nodes, a page's fences
// (fence) and whatever else it holds.
export async function built(nodes) {
  const tree = { type: "root", children: nodes };
  await rehypeShiki()(tree);
  return toHtml(tree);
}

export function findChrome() {
  const candidates = [
    process.env.NOMI_CHROME,
    "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    "/usr/bin/google-chrome",
    "/usr/bin/google-chrome-stable",
    "/usr/bin/chromium",
    "/usr/bin/chromium-browser",
  ];
  return candidates.find((p) => p && existsSync(p)) || null;
}

const TYPES = { ".mjs": "text/javascript", ".js": "text/javascript", ".wasm": "application/wasm", ".scm": "text/plain", ".css": "text/css" };

// serve answers page at / and the client's files under /nomi/, and files,
// contents by path (/nomi/sem/<hash>.json), at theirs. The server's
// requests are the paths it was asked for, in order.
export function serve(page, files = {}) {
  const server = createServer((req, res) => {
    const path = new URL(req.url, "http://localhost").pathname;
    server.requests.push(path);
    if (Object.hasOwn(files, path)) {
      res.writeHead(200, { "content-type": path.endsWith(".json") ? "application/json" : "application/octet-stream" });
      res.end(files[path]);
      return;
    }
    if (path === "/") {
      res.writeHead(200, { "content-type": "text/html" });
      res.end(page);
      return;
    }
    const name = path.replace(/^\/nomi\//, "");
    // The client as the source tree holds it, the rest as staged.
    let file = null;
    if (path === "/tour.css") file = join(TOUR, "src/styles/tour.css");
    else if (["tour-client.mjs", "highlight.mjs", "sound.mjs", "sound-player.mjs", "run-worker.js"].includes(name) || /^engine\/[a-z]+\.mjs$/.test(name)) file = join(TOUR, "src/lib", name);
    else if (path.startsWith("/nomi/") && !name.includes("..")) file = join(TOUR, "public/nomi", name);
    if (!file || !existsSync(file)) {
      res.writeHead(404);
      res.end();
      return;
    }
    const ext = name.slice(name.lastIndexOf("."));
    res.writeHead(200, { "content-type": TYPES[ext] || "application/octet-stream" });
    res.end(readFileSync(file));
  });
  server.requests = [];
  return new Promise((resolve) => server.listen(0, "127.0.0.1", () => resolve(server)));
}

// openPage starts headless Chrome on url and answers evaluate(expression),
// which awaits the expression's promise over the DevTools protocol, and
// send(method, params), which sends any of the protocol's commands (a key
// press through Input.dispatchKeyEvent). Its close ends once the profile can be
// removed.
export async function openPage(chrome, url, profile) {
  const proc = spawn(chrome, [
    "--headless=new",
    "--disable-gpu",
    "--no-first-run",
    "--no-default-browser-check",
    `--user-data-dir=${profile}`,
    "--remote-debugging-port=0",
    "--window-size=1200,2400",
    url,
  ]);
  // Chrome's other processes can write to the profile after the first one has
  // exited, as they do on Linux. "close" comes when none holds its output.
  const closed = new Promise((resolve) => proc.on("close", resolve));
  const close = async () => {
    proc.kill();
    let timer;
    const late = new Promise((resolve) => (timer = setTimeout(resolve, 20000)));
    await Promise.race([closed, late]);
    clearTimeout(timer);
  };
  try {
    const wsURL = await new Promise((resolve, reject) => {
      let err = "";
      const timer = setTimeout(() => reject(new Error("Chrome did not start:\n" + err)), 20000);
      proc.stderr.on("data", (d) => {
        err += d;
        const m = /DevTools listening on (ws:\/\/\S+)/.exec(err);
        if (m) {
          clearTimeout(timer);
          resolve(m[1]);
        }
      });
      proc.on("exit", () => reject(new Error("Chrome exited:\n" + err)));
    });
    const port = new URL(wsURL).port;
    let target = null;
    for (let i = 0; i < 50 && !target; i++) {
      const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
      target = targets.find((t) => t.type === "page" && t.url.startsWith(url));
      if (!target) await new Promise((r) => setTimeout(r, 100));
    }
    if (!target) throw new Error("Chrome opened no page at " + url);
    const ws = new WebSocket(target.webSocketDebuggerUrl);
    await new Promise((resolve, reject) => {
      ws.onopen = resolve;
      ws.onerror = reject;
    });
    let seq = 0;
    const waiting = new Map();
    ws.onmessage = (e) => {
      const m = JSON.parse(e.data);
      const done = waiting.get(m.id);
      if (done) {
        waiting.delete(m.id);
        done(m);
      }
    };
    const send = (method, params) =>
      new Promise((resolve, reject) => {
        const id = ++seq;
        waiting.set(id, (m) => (m.error ? reject(new Error(m.error.message)) : resolve(m.result)));
        ws.send(JSON.stringify({ id, method, params }));
      });
    const evaluate = async (expression) => {
      const result = await send("Runtime.evaluate", { expression, awaitPromise: true, returnByValue: true });
      const thrown = result?.exceptionDetails;
      if (thrown) throw new Error(thrown.exception?.description || thrown.text);
      return result.result.value;
    };
    // Wait out the navigation to url, which replaces the page's first
    // execution context.
    for (let i = 0; ; i++) {
      const state = await evaluate(`location.href + " " + document.readyState`).catch(() => "");
      if (state === url + " complete") break;
      if (i === 200) throw new Error("Chrome did not load " + url + ": " + state);
      await new Promise((r) => setTimeout(r, 50));
    }
    return {
      evaluate,
      send,
      close() {
        ws.close();
        return close();
      },
    };
  } catch (err) {
    await close();
    throw err;
  }
}
