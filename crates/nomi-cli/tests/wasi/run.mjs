// Runs a module under Node's own WASI, over this process's standard streams:
//
//     node run.mjs '{"module": "...", "args": [], "env": {}, "preopens": {}}'
//
// It exits with the module's status.

import { readFileSync } from "node:fs";
import { WASI } from "node:wasi";

const { module, args = [], env = {}, preopens = {} } = JSON.parse(process.argv[2]);
const wasi = new WASI({ version: "preview1", args: [module, ...args], env, preopens, returnOnExit: true });
const { instance } = await WebAssembly.instantiate(readFileSync(module), wasi.getImportObject());
process.exitCode = wasi.start(instance);
