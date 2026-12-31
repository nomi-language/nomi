// The module, and the one way to ask it something: a request and its answer
// are JSON. Its `_start` answers the first request and `__main_void`, the same
// function without the set-up, each one after that, so what it holds stays
// from one to the next.

import { Wasi } from "./wasi.mjs";

const encoder = new TextEncoder(), decoder = new TextDecoder();

export class Nomi {
  /** Of the bytes, or the compiled module, of `nomi-web.wasm`. */
  static async load(source) {
    const of = new Nomi();
    of.module = source instanceof WebAssembly.Module ? source : await WebAssembly.compile(source);
    return of;
  }

  /** The most memory, in bytes, that any instance had. */
  peak = 0;

  ask(request) {
    if (!this.instance) this.start();
    const { wasi, instance } = this;
    wasi.input = encoder.encode(JSON.stringify(request));
    wasi.output = [];
    wasi.errors = [];
    try {
      if (this.begun) instance.exports.__main_void();
      else {
        this.begun = true;
        instance.exports._start();
      }
    } catch (error) {
      // What it held is as the failure left it, so the next request gets a
      // new one.
      this.instance = undefined;
      const said = decoder.decode(joined(wasi.errors)).trim();
      throw new Error(said || String(error));
    } finally {
      this.peak = Math.max(this.peak, wasi.memory.buffer.byteLength);
    }
    return JSON.parse(decoder.decode(joined(wasi.output)));
  }

  start() {
    this.wasi = new Wasi();
    // The module is too big for the page's own thread to compile at once, and
    // is compiled already. An instance of it is made at once.
    this.instance = new WebAssembly.Instance(this.module, this.wasi.importsOf(this.module));
    this.wasi.memory = this.instance.exports.memory;
    this.begun = false;
  }
}

function joined(parts) {
  const out = new Uint8Array(parts.reduce((n, x) => n + x.length, 0));
  let at = 0;
  for (const part of parts) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}
