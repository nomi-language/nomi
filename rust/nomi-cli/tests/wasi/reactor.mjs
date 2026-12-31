// Drives the modules that `main.rs` built in its directory through the
// `nomi-wasi.js` that a build wrote there, and prints a line for each thing it
// asks:
//
//     node reactor.mjs <directory>

import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const dir = process.argv[2];
const file = (name) => readFileSync(join(dir, name));
const { loadRuntime } = await import(pathToFileURL(join(dir, "app/nomi-wasi.js")).href);
const show = (label, value) => console.log(`${label}: ${typeof value === "string" ? value : JSON.stringify(value)}`);
const why = (asked) => asked.then(() => "no error", (e) => e.message);

const app = await loadRuntime(file("app/game.wasm"));
let written = "";
const game = await app.load(undefined, { args: ["Ada"], onStdout: (text) => (written += text) });
show("exports", game.exports);
show("first", await game.call("add", { name: "one", n: 1 }));
show("second", await game.call("add", { name: "two", n: 2 }));
show("booted once", written);
show("a big Int", String(await game.call("double", 9007199254740993n)));
show("no value", await game.call("nothing"));
show("a fault", await why(game.call("divide", 1, 0)));
show("the wrong name", await why(game.call("nope")));
show("the wrong count", await why(game.call("double")));
show("the wrong type", await why(game.call("double", "x")));
show("third", await game.call("add", { name: "three", n: 3 }));
show("main", await app.run(undefined, { args: ["Bo"], stdin: "a line\n" }));
show("a failed boot", await why(app.load()));

const slow = await app.load(undefined, { args: ["Ada"], onStdout() {}, timeoutMs: 100 });
show("too long", await why(slow.call("forever")));
show("after that", await slow.call("double", 4));
show("held", await why(app.load(undefined, { args: ["Ada"], std: ["std::startup"] })));
show("allowed", (await app.load(undefined, { args: ["Ada"], onStdout() {}, std: ["std::io", "std::startup"] })).exports.length);
show("no such module", await why(app.load(undefined, { std: ["std::ioo"] })));
show("a host function", await why(app.load(undefined, { hosts: { greet: () => 1 } })));
show("two programs", await why(app.load(file("game.nomic"))));

const vm = await loadRuntime(file("vm/nomi-vm-reactor.wasm"));
const words = await vm.load(file("words.nomic"));
show("words", [words.exports, await words.call("shout", "hi")]);
show("words main", await vm.run(file("words.nomic")));
show("nothing", await why(vm.load()));
show("no program", await why(vm.load(new TextEncoder().encode("not a program"))));

// What the exports say of a call that is not right, which no loader makes.
const { WASI } = await import("node:wasi");
const wasi = new WASI({ version: "preview1" });
const { instance } = await WebAssembly.instantiate(file("vm/nomi-vm-reactor.wasm"), wasi.getImportObject());
wasi.initialize(instance);
const x = instance.exports;
show("the exports", Object.keys(x).sort().join(" "));
const put = (data) => {
  const bytes = Buffer.from(data);
  const at = x.nomi_alloc(bytes.length) >>> 0;
  new Uint8Array(x.memory.buffer, at, bytes.length).set(bytes);
  return [at, bytes.length];
};
const take = (packed) => {
  const [at, length] = [Number(BigInt.asUintN(64, packed) >> 32n), Number(packed & 0xffffffffn)];
  const text = Buffer.from(new Uint8Array(x.memory.buffer, at, length)).toString();
  x.nomi_free(at, length);
  return text;
};
show("called early", take(x.nomi_call(...put("shout"), ...put("[]"))));
show("a null pointer", take(x.nomi_call(0, 5, ...put("[]"))));
show("other memory", take(x.nomi_call(64, 5, ...put("[]"))));
show("an unknown option", take(x.nomi_load_with(...put(""), ...put('{"stdd": []}'))));
show("no options", take(x.nomi_load_with(...put(""), ...put("[]"))));
show("a wrong time", take(x.nomi_load_with(...put(""), ...put('{"timeout_ms": 1.5}'))));
show("loaded", take(x.nomi_load(...put(file("words.nomic")))));
show("loaded again", take(x.nomi_load(...put(file("words.nomic")))));
show("called", take(x.nomi_call_with(...put("shout"), ...put('["<&>"]'), ...put('{"timeout_ms": 5000}'))));
