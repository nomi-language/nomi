// The module, and the one way to ask it something: a request and its answer
// are JSON. Its `_start` answers the first request and `__main_void`, the same
// function without the set-up, each one after that, so what it holds stays
// from one to the next.

import { joined, Wasi } from "./wasi.mjs";
import { Modules } from "./webassembly.mjs";

const encoder = new TextEncoder(), decoder = new TextDecoder();

/** The module failed, and what it held is as the failure left it. */
export class Broken extends Error {}

export class Nomi {
  /** Of the bytes, or the compiled module, of `nomi-web.wasm`. */
  static async load(source) {
    const of = new Nomi();
    of.module = source instanceof WebAssembly.Module ? source : await WebAssembly.compile(source);
    return of;
  }

  /** Called when an instance stops, for one who holds something in it. */
  stopped = undefined;

  /** The most memory, in bytes, that any instance had. */
  peak = 0;

  ask(request) {
    if (!this.instance) this.start();
    return JSON.parse(decoder.decode(this.run(encoder.encode(JSON.stringify(request)))));
  }

  /** What the module writes when it is given `input`. It is called again while
   * it runs when a module of the program's calls an import. */
  run(input) {
    const { wasi, instance } = this;
    const { input: before, output, errors } = wasi;
    Object.assign(wasi, { input, output: [], errors: [] });
    try {
      if (this.begun) instance.exports.__main_void();
      else {
        this.begun = true;
        instance.exports._start();
      }
      return joined(wasi.output);
    } catch (error) {
      // The next request gets a new one.
      this.instance = undefined;
      this.stopped?.();
      if (error instanceof Broken) throw error;
      throw new Broken(decoder.decode(joined(wasi.errors)).trim() || String(error));
    } finally {
      this.peak = Math.max(this.peak, wasi.memory.buffer.byteLength);
      Object.assign(wasi, { input: before, output, errors });
    }
  }

  start() {
    const modules = new Modules(() => this.run(new Uint8Array(0)), Broken);
    this.wasi = new Wasi({ webassembly: (request) => modules.ask(request) });
    // The module is too big for the page's own thread to compile at once, and
    // is compiled already. An instance of it is made at once.
    this.instance = new WebAssembly.Instance(this.module, this.wasi.importsOf(this.module));
    this.wasi.memory = this.instance.exports.memory;
    this.begun = false;
  }
}
