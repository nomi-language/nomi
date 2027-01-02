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
show("two programs", await why(app.load(file("game.nomic"))));

const vm = await loadRuntime(file("vm/nomi-vm-reactor.wasm"));
const words = await vm.load(file("words.nomic"));
show("words", [words.exports, await words.call("shout", "hi")]);
show("words main", await vm.run(file("words.nomic")));
show("nothing", await why(vm.load()));
show("no program", await why(vm.load(new TextEncoder().encode("not a program"))));

// Programs with `host fn`s of their own, which the host answers.
const table = {
  add: (a, b) => a + b,
  greet: (name) => `hello, ${name}`,
  "helpers/util.shout": (text) => text.toUpperCase(),
  mirror: (p) => ({ x: p.y, y: p.x }),
  note: (text) => {
    if (text === "boom") throw new Error(`the host refused ${text}`);
  },
};
const keys = Object.keys(table);
const hosted = file("app.nomic");
const { greet: _, ...most } = table;
const asks = await vm.load(hosted, { hosts: table });
show("hosted", asks.exports);
show("sum", await asks.call("sum", 2, 3));
show("hello", await asks.call("hello", "ada"));
show("a struct", await asks.call("flip", 1, 2));
show("no result", await asks.call("told", "fine"));
show("a host that throws", await why(asks.call("told", "boom")));
show("after that", await asks.call("sum", 4, 5));
show("one that is not listed", await why(vm.load(hosted, { hosts: most })));
show("none listed", await why(vm.load(hosted)));
show("held", await why(vm.load(hosted, { hosts: table, host: Object.keys(most) })));
show("held by std", await why(vm.load(hosted, { hosts: table, std: [] })));
show("all allowed", (await vm.load(hosted, { hosts: table, std: [], host: keys })).exports.length);
show("allowed and not there", await why(vm.load(hosted, { hosts: table, host: [...keys, "lookup"] })));
show("a function value", await why(vm.load(file("function.nomic"), { hosts: { apply: () => 1 } })));
const result = await vm.load(file("result.nomic"), {
  hosts: { lookup: (id) => (id === 1 ? { Ok: "ada" } : id === 2 ? { Err: "no user 2" } : 3) },
});
show("an Ok", await result.call("find", 1));
show("an Err", await result.call("find", 2));
show("an Err passed on", await result.call("found", 2));
show("of another type", await why(result.call("find", 3)));
show("more than it has", (await vm.load(file("words.nomic"), { hosts: table })).exports);
const built = await loadRuntime(file("hosted/app.wasm"));
show("built in", await (await built.load(undefined, { hosts: table })).call("sum", 1, 2));

// What the exports say of a call that is not right, which no loader makes.
const { WASI } = await import("node:wasi");
const wasi = new WASI({ version: "preview1" });
const nomi = { host_call: () => 0n };
const { instance } = await WebAssembly.instantiate(file("vm/nomi-vm-reactor.wasm"), { ...wasi.getImportObject(), nomi });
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

// What a host answers that no loader makes.
const others = new WASI({ version: "preview1" });
let y; // the instance's exports, once it is instantiated
let answers;
const own = { host_call: () => answers() };
({ exports: y } = (await WebAssembly.instantiate(file("vm/nomi-vm-reactor.wasm"), { ...others.getImportObject(), nomi: own })).instance);
others.initialize({ exports: y });
const given = (text) => {
  const bytes = Buffer.from(text);
  const at = y.nomi_alloc(bytes.length) >>> 0;
  new Uint8Array(y.memory.buffer, at, bytes.length).set(bytes);
  return [at, bytes.length];
};
const said = (packed) => {
  const [at, length] = [Number(BigInt.asUintN(64, packed) >> 32n), Number(packed & 0xffffffffn)];
  return Buffer.from(new Uint8Array(y.memory.buffer, at, length)).toString();
};
const at = ([start, length]) => (BigInt(start) << 32n) | BigInt(length);
const sum = () => said(y.nomi_call(...given("sum"), ...given("[1, 2]")));
show("hosted again", said(y.nomi_load_with(...given(hosted), ...given(JSON.stringify({ host_calls: keys })))).slice(0, 6));
for (const [label, answer] of [
  ["no buffer", () => 0n],
  ["other memory", () => at([64, 5])],
  ["no answer", () => at(given("[]"))],
  ["a big answer", () => at(given('{"ok": 12345678901234567890123}'))],
  ["the wrong type", () => at(given('{"ok": "three"}'))],
  ["a call back", () => at(given(JSON.stringify({ error: said(y.nomi_call(...given("sum"), ...given("[1, 2]"))) })))],
]) {
  answers = answer;
  show(label, sum());
}
