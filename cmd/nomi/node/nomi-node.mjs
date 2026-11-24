// nomi-node.mjs, written by `nomi build --target js/wasm` and `nomi build-vm
// --target js/wasm` beside the module and wasm_exec.js: it runs a js/wasm
// module under Node 22 or later, with nothing else installed.
//
//   node nomi-node.mjs <module.wasm> [args...]
//
// The module gets the words after its path as its arguments, this process's
// environment, standard input and output, and Node's file system, through
// which it reads its program from its own file. Its exit status is the
// process's.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import process from "node:process";

if (process.argv.length < 3) {
  console.error("usage: node nomi-node.mjs <module.wasm> [args...]");
  process.exit(1);
}

// wasm_exec.js reads these globals when it runs, and installs stubs that
// fail every call for the ones it finds missing.
globalThis.fs = fs;
globalThis.path = path;
await import(new URL("./wasm_exec.js", import.meta.url).href);

const go = new globalThis.Go();
go.argv = process.argv.slice(2);
go.env = { TMPDIR: os.tmpdir(), ...process.env };
go.exit = (code) => process.exit(code);
const { instance } = await WebAssembly.instantiate(fs.readFileSync(go.argv[0]), go.importObject);
process.on("exit", (code) => {
  // Node exits when nothing is pending. A module still running then is
  // waiting on itself: resuming it once makes it report the deadlock.
  if (code === 0 && !go.exited) {
    go._pendingEvent = { id: 0 };
    go._resume();
  }
});
await go.run(instance);
