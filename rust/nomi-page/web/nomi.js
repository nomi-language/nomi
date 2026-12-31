// nomi.js loads and runs a Nomi program built by `nomi build --web`.
//
//   import { run } from "./nomi.js";
//   const { exitCode, fatal, files } = await run("./app.wasm", {
//     args: [],                 // Startup.args
//     env: {},                  // Startup.env; NOMI_COLOR=never unless set here
//     stdout: (text) => {},     // text as written; default console.log per line
//     stderr: (text) => {},     // default console.error per line
//     stdin: "all of it\n",     // or async () => string | null; default: end of input
//     timeoutMs: 10_000,        // stop the program after this long (exit 124)
//     signal,                   // an AbortSignal that stops it (exit 130)
//     worker: true,             // false runs on the page's own thread
//     files: { "data/prices.csv": csvText },  // the files std/fs sees: string or Uint8Array
//     canvas,                   // a <canvas> std::canvas draws on, handed over once
//     stop,                     // an AbortSignal that closes the canvas: next_input answers None
//     locales: "./locales/",    // where Locale.load fetches <tag>.nomil; default beside app.wasm
//   });
//   // files: every file in the program's file system when it ended, by
//   // path, as Uint8Array
//
// The program's file system is in memory. It starts with the `files` the
// run is given, by path (relative to the program's working directory,
// /work), and run answers every file in it when the program ends.
//
// A program with exported functions (`export fn`) is loaded once and called
// any number of times:
//
//   import { load } from "./nomi.js";
//   const nomi = await load("./app.wasm", { stdout, stderr, args, env, locales });
//   let game = await nomi.call("new_game", "pipeline");  // values cross as JSON
//   game = await nomi.call("guess", game, "e");
//   await nomi.exports();     // [{ name, params: [{ name, type }], result, signature }]
//   nomi.close();             // stops its worker
//
// load starts the program in its own worker, runs its main first when it
// has one (its output goes to stdout like run's), and resolves when the
// functions can be called. Calls run one at a time, in the order they are
// made. A call that fails (a trap, an argument its parameter's FromJson
// refuses) rejects with an Error whose message is the Nomi diagnostic, and
// the program stays loaded. nomi.d.ts beside this file types each call.
//
// This one ES module is the page's loader and the module worker each run
// executes in: run and load start `new Worker(new URL(import.meta.url), { type:
// "module" })`, and the copy that finds itself in a worker serves the page.
// The scripts in engine/ run the program there. Each run gets a fresh instance,
// so a runaway program can be stopped and the page stays responsive. A module is
// fetched and compiled once per URL and shared by every later run.
//
// A program that lists its locales has only those of `[i18n].web_embedded` in
// app.wasm. Its Locale.load fetches the file of each other one the first time.
//
// Imported by a page with an element carrying `data-nomi-program="app.wasm"`,
// it mounts a terminal on that element and runs the program: this is what
// the index.html beside it does, with no inline script.

import { runProgram } from "./engine/program.mjs";

const SECTION = "nomi.image";

