// The modules that a program runs with `std::wasm`, on the page's own engine.
// `run/page.rs` in `nomi-wasm` asks for them and says what a request is.

const encoder = new TextEncoder(), decoder = new TextDecoder();

export class Modules {
  /** What the program holds, by the numbers it has for them. */
  held = new Map();
  last = 0;

  /** `answer` has the engine answer the import that `asked` says, and an error
   * that is `Broken` is the end of the engine. */
  constructor(answer, Broken) {
    Object.assign(this, { answer, Broken });
    this.does = [, this.compile, this.instantiate, this.call, this.read, this.write, this.size, this.free, this.asks, this.answers];
  }

  ask(request) {
    const id = viewOf(request).getUint32(1, true);
    try {
      return answerOf(1, this.does[request[0]].call(this, this.held.get(id), request.subarray(5), id));
    } catch (error) {
      if (error instanceof this.Broken) throw error;
      return answerOf(0, encoder.encode(error?.message ?? String(error)));
    }
  }

  hold(value) {
    this.held.set(++this.last, value);
    return bytesOf(4, (view) => view.setUint32(0, this.last, true));
  }

  compile(_, data) {
    return this.hold(new WebAssembly.Module(data));
  }

  instantiate(module) {
    const imports = {};
    WebAssembly.Module.imports(module).forEach(({ module: from, name }, at) => {
      (imports[from] ??= {})[name] = (...args) => this.called(at, args);
    });
    const { exports } = new WebAssembly.Instance(module, imports);
    const memory = Object.values(exports).find((x) => x instanceof WebAssembly.Memory);
    return this.hold({ exports, memory });
  }

  call({ exports }, rest) {
    const length = 4 + viewOf(rest).getUint32(0, true);
    const result = exports[decoder.decode(rest.subarray(4, length))](...valuesOf(rest.subarray(length)));
    return crossing(result === undefined ? [] : Array.isArray(result) ? result : [result]);
  }

  /** What an import does. The engine asks what it is given and says what it
   * answers, or says nothing, and then the module stops. */
  called(at, args) {
    this.asked = [at, args];
    this.said = undefined;
    this.answer();
    const said = this.said;
    this.said = undefined;
    if (!said) throw new Error("std::wasm: an import failed");
    return said.length > 1 ? said : said[0];
  }

  asks() {
    const [at, args] = this.asked;
    const values = crossing(args);
    return bytesOf(4 + values.length, (view, all) => {
      view.setUint32(0, at, true);
      all.set(values, 4);
    });
  }

  answers(_, rest) {
    this.said = valuesOf(rest);
  }

  size({ memory }) {
    return bytesOf(8, (view) => view.setFloat64(0, memory?.buffer.byteLength ?? 0, true));
  }

  read({ memory }, rest) {
    const view = viewOf(rest);
    return new Uint8Array(memory.buffer, view.getUint32(0, true), view.getUint32(4, true));
  }

  write({ memory }, rest) {
    new Uint8Array(memory.buffer).set(rest.subarray(4), viewOf(rest).getUint32(0, true));
  }

  free(_, __, id) {
    this.held.delete(id);
  }
}

const viewOf = (bytes) => new DataView(bytes.buffer, bytes.byteOffset, bytes.length);

function bytesOf(length, fill) {
  const all = new Uint8Array(length);
  fill(viewOf(all), all);
  return all;
}

/** Whether it was done, how long the rest is, and the rest. */
function answerOf(did, rest = new Uint8Array(0)) {
  return bytesOf(5 + rest.length, (view, all) => {
    view.setUint8(0, did);
    view.setUint32(1, rest.length, true);
    all.set(rest, 5);
  });
}

// A value is whether it is an integer of 64 bits, and eight bytes.

function crossing(values) {
  return bytesOf(9 * values.length, (view) =>
    values.forEach((value, i) => {
      const is64 = typeof value === "bigint";
      view.setUint8(9 * i, is64 ? 1 : 0);
      if (is64) view.setBigInt64(9 * i + 1, value, true);
      else view.setFloat64(9 * i + 1, value, true);
    }),
  );
}

function valuesOf(bytes) {
  const view = viewOf(bytes), values = [];
  for (let at = 0; at < bytes.length; at += 9) {
    values.push(view.getUint8(at) === 1 ? view.getBigInt64(at + 1, true) : view.getFloat64(at + 1, true));
  }
  return values;
}
