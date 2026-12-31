// What of WASI preview 1 the module calls: files that are in memory below one
// directory, standard input and output as bytes, the clocks, randomness, and a
// wait. A page has none of the rest, and a call for that answers "not
// supported".

const OK = 0, BADF = 8, EXIST = 20, INVAL = 28, ISDIR = 31, NOENT = 44, NOTDIR = 54, NOTEMPTY = 55, NOTSUP = 58;
const DIRECTORY = 3, FILE = 4;
const encoder = new TextEncoder(), decoder = new TextDecoder();

/** A program that ended by its own exit, which main's return does not do. */
export class Exit extends Error {
  constructor(status) {
    super(`exit ${status}`);
    this.status = status;
  }
}

const directory = () => ({ entries: new Map(), at: now() });
const file = () => ({ data: new Uint8Array(0), size: 0, at: now() });
const now = () => BigInt(Math.round(Date.now() * 1e3)) * 1000n;

/** Waits without going back to the page, which only a worker may do. */
function pause(ms) {
  if (!(ms > 0)) return;
  if (typeof SharedArrayBuffer !== "undefined") {
    Atomics.wait(new Int32Array(new SharedArrayBuffer(4)), 0, 0, ms);
    return;
  }
  for (const end = performance.now() + ms; performance.now() < end; );
}

export class Wasi {
  /** Of a device's name in `/dev`, what answers the bytes that a program writes
   * to it at once with the bytes that it then reads. */
  constructor(devices = {}) {
    this.root = directory();
    const all = directory();
    for (const [name, ask] of Object.entries(devices)) all.entries.set(name, { ...file(), ask });
    this.root.entries.set("dev", all);
    this.input = new Uint8Array(0);
    this.output = [];
    this.errors = [];
    this.open = new Map([[3, { node: this.root, path: "/" }]]);
    this.next = 4;
    const calls = {};
    for (const name of Object.getOwnPropertyNames(Wasi.prototype)) {
      if (/^(fd|path|clock|random|environ|args|poll|proc|sched|sock)_/.test(name)) calls[name] = this[name].bind(this);
    }
    this.imports = new Proxy(calls, { get: (of, name) => of[name] ?? (() => NOTSUP) });
  }

  /** The imports `module` asks for. */
  importsOf(module) {
    const out = {};
    for (const { module: from, name } of WebAssembly.Module.imports(module)) (out[from] ??= {})[name] = this.imports[name];
    return out;
  }

  get view() {
    // The memory's buffer is another one after it grows.
    if (this.held?.buffer !== this.memory.buffer) this.held = new DataView(this.memory.buffer);
    return this.held;
  }

  bytes(at, len) {
    return new Uint8Array(this.memory.buffer, at, len);
  }

  *vectors(at, count) {
    for (let i = 0; i < count; i++, at += 8) yield this.bytes(this.view.getUint32(at, true), this.view.getUint32(at + 4, true));
  }

  /** The directory a path is in and its last name, or an error's number. */
  find(fd, at, len) {
    const from = this.open.get(fd)?.node;
    if (!from?.entries) return { error: from ? NOTDIR : BADF };
    const parts = [];
    for (const part of decoder.decode(this.bytes(at, len)).split("/")) {
      if (part === "..") parts.pop();
      else if (part !== "" && part !== ".") parts.push(part);
    }
    const name = parts.pop();
    let dir = from;
    for (const part of parts) {
      dir = dir.entries.get(part);
      if (!dir) return { error: NOENT };
      if (!dir.entries) return { error: NOTDIR };
    }
    return { dir, name, node: name === undefined ? dir : dir.entries.get(name) };
  }

  stat(at, node) {
    this.bytes(at, 64).fill(0);
    this.view.setUint8(at + 16, node.entries ? DIRECTORY : FILE);
    this.view.setBigUint64(at + 24, 1n, true);
    this.view.setBigUint64(at + 32, BigInt(node.size ?? 0), true);
    for (const time of [40, 48, 56]) this.view.setBigUint64(at + time, node.at, true);
    return OK;
  }

  /** The one variable: the zone that the browser shows its clocks in. */
  get variable() {
    return encoder.encode(`TZ=${Intl.DateTimeFormat().resolvedOptions().timeZone}\0`);
  }
  environ_sizes_get(count, size) {
    this.view.setUint32(count, 1, true);
    this.view.setUint32(size, this.variable.length, true);
    return OK;
  }
  environ_get(list, at) {
    this.view.setUint32(list, at, true);
    this.bytes(at, this.variable.length).set(this.variable);
    return OK;
  }
  args_sizes_get(count, size) {
    this.view.setUint32(count, 0, true);
    this.view.setUint32(size, 0, true);
    return OK;
  }
  args_get() { return OK; }
  sched_yield() { return OK; }
  proc_exit(status) { throw new Exit(status); }

  clock_time_get(id, _, at) {
    const time = id === 0 ? now() : BigInt(Math.round(performance.now() * 1e6));
    this.view.setBigUint64(at, time, true);
    return OK;
  }
  clock_res_get(_, at) {
    this.view.setBigUint64(at, 1000n, true);
    return OK;
  }

  random_get(at, len) {
    for (let i = 0; i < len; i += 65536) crypto.getRandomValues(this.bytes(at + i, Math.min(65536, len - i)));
    return OK;
  }

  // Each subscription is a time to wait: nothing else is waited for.
  poll_oneoff(from, to, count, said) {
    let first = Infinity, of = 0n;
    for (let i = 0; i < count; i++) {
      const at = from + 48 * i;
      if (this.view.getUint8(at + 8) !== 0) return NOTSUP;
      let ms = Number(this.view.getBigUint64(at + 24, true)) / 1e6;
      if (this.view.getUint16(at + 40, true) & 1) ms -= this.view.getUint32(at + 16, true) === 0 ? Date.now() : performance.now();
      if (ms < first) [first, of] = [ms, this.view.getBigUint64(at, true)];
    }
    pause(first);
    this.bytes(to, 32).fill(0);
    this.view.setBigUint64(to, of, true);
    this.view.setUint32(said, 1, true);
    return OK;
  }

  fd_prestat_get(fd, at) {
    if (fd !== 3) return BADF;
    this.view.setUint32(at, 0, true);
    this.view.setUint32(at + 4, 1, true);
    return OK;
  }
  fd_prestat_dir_name(fd, at, len) {
    if (fd !== 3) return BADF;
    if (len < 1) return INVAL;
    this.bytes(at, 1)[0] = 0x2f;
    return OK;
  }
  fd_fdstat_get(fd, at) {
    const open = this.open.get(fd);
    if (!open && fd > 2) return BADF;
    this.bytes(at, 24).fill(0);
    this.view.setUint8(at, open ? (open.node.entries ? DIRECTORY : FILE) : 2);
    this.view.setBigUint64(at + 8, ~0n & 0xffffffffffffffffn, true);
    this.view.setBigUint64(at + 16, 0xffffffffffffffffn, true);
    return OK;
  }
  fd_fdstat_set_flags() { return OK; }
  fd_close(fd) { return this.open.delete(fd) ? OK : BADF; }
  fd_sync() { return OK; }
  fd_filestat_get(fd, at) {
    const open = this.open.get(fd);
    return open ? this.stat(at, open.node) : BADF;
  }
  fd_filestat_set_size(fd, size) {
    const node = this.open.get(fd)?.node;
    if (!node) return BADF;
    grow(node, Number(size));
    node.data.fill(0, Number(size));
    node.size = Number(size);
    return OK;
  }

  fd_read(fd, at, count, said) {
    let from, read = 0;
    const open = this.open.get(fd);
    if (fd === 0) from = this.input;
    else if (!open) return BADF;
    else if (open.node.entries) return ISDIR;
    else if (open.node.ask) from = open.said;
    else from = open.node.data.subarray(Math.min(open.at, open.node.size), open.node.size);
    for (const into of this.vectors(at, count)) {
      const part = from.subarray(read, read + into.length);
      into.set(part);
      read += part.length;
    }
    if (fd === 0) this.input = from.subarray(read);
    else if (open.node.ask) open.said = from.subarray(read);
    else open.at += read;
    this.view.setUint32(said, read, true);
    return OK;
  }

  fd_write(fd, at, count, said) {
    let wrote = 0;
    const open = this.open.get(fd);
    if (!open && fd !== 1 && fd !== 2) return BADF;
    if (open?.node.ask) {
      const asked = joined([...this.vectors(at, count)]);
      open.said = open.node.ask(asked);
      this.view.setUint32(said, asked.length, true);
      return OK;
    }
    for (const part of this.vectors(at, count)) {
      wrote += part.length;
      if (!open) {
        (fd === 1 ? this.output : this.errors).push(part.slice());
        continue;
      }
      const { node } = open;
      if (open.appends) open.at = node.size;
      grow(node, open.at + part.length);
      node.data.set(part, open.at);
      open.at += part.length;
      node.size = Math.max(node.size, open.at);
      node.at = now();
    }
    this.view.setUint32(said, wrote, true);
    return OK;
  }

  fd_seek(fd, by, whence, said) {
    const open = this.open.get(fd);
    if (!open) return BADF;
    const from = [0, open.at, open.node.size][whence];
    if (from === undefined || from + Number(by) < 0) return INVAL;
    open.at = from + Number(by);
    this.view.setBigUint64(said, BigInt(open.at), true);
    return OK;
  }

  fd_readdir(fd, at, len, cookie, said) {
    const node = this.open.get(fd)?.node;
    if (!node) return BADF;
    if (!node.entries) return NOTDIR;
    const all = [[".", node], ["..", node], ...node.entries];
    const end = at + len;
    let to = at;
    for (let i = Number(cookie); i < all.length && to < end; i++) {
      const name = encoder.encode(all[i][0]);
      const entry = new Uint8Array(24 + name.length);
      const view = new DataView(entry.buffer);
      view.setBigUint64(0, BigInt(i + 1), true);
      view.setUint32(16, name.length, true);
      view.setUint8(20, all[i][1].entries ? DIRECTORY : FILE);
      entry.set(name, 24);
      // One that does not fit is cut, and asked for again.
      const part = entry.subarray(0, end - to);
      this.bytes(to, part.length).set(part);
      to += part.length;
    }
    this.view.setUint32(said, to - at, true);
    return OK;
  }

  path_open(fd, _, at, len, how, rights, inheriting, flags, said) {
    const { error, dir, name, node: found } = this.find(fd, at, len);
    if (error) return error;
    const [creates, isDirectory, isNew, truncates] = [1, 2, 4, 8].map((x) => (how & x) !== 0);
    let node = found;
    if (node && creates && isNew) return EXIST;
    if (node && isDirectory && !node.entries) return NOTDIR;
    if (!node) {
      if (!creates) return NOENT;
      dir.entries.set(name, (node = file()));
    }
    if (truncates) node.size = 0;
    this.open.set(this.next, { node, at: 0, said: new Uint8Array(0), appends: (flags & 1) !== 0 });
    this.view.setUint32(said, this.next++, true);
    return OK;
  }
  path_filestat_get(fd, _, at, len, to) {
    const { error, node } = this.find(fd, at, len);
    return error || (node ? this.stat(to, node) : NOENT);
  }
  path_create_directory(fd, at, len) {
    const { error, dir, name, node } = this.find(fd, at, len);
    if (error || node) return error || EXIST;
    dir.entries.set(name, directory());
    return OK;
  }
  path_remove_directory(fd, at, len) {
    const { error, dir, name, node } = this.find(fd, at, len);
    if (error || !node) return error || NOENT;
    if (!node.entries) return NOTDIR;
    if (node.entries.size > 0) return NOTEMPTY;
    dir.entries.delete(name);
    return OK;
  }
  path_unlink_file(fd, at, len) {
    const { error, dir, name, node } = this.find(fd, at, len);
    if (error || !node) return error || NOENT;
    if (node.entries) return ISDIR;
    dir.entries.delete(name);
    return OK;
  }
  path_rename(fd, at, len, toFd, toAt, toLen) {
    const from = this.find(fd, at, len), to = this.find(toFd, toAt, toLen);
    if (from.error || to.error || !from.node) return from.error || to.error || NOENT;
    from.dir.entries.delete(from.name);
    to.dir.entries.set(to.name, from.node);
    return OK;
  }
  // No file here is a link.
  path_readlink(fd, at, len) {
    const { error, node } = this.find(fd, at, len);
    return error || (node ? INVAL : NOENT);
  }
}

/** Puts a file at `path`, below directories that are made. */
export function put(wasi, path, data) {
  const parts = path.split("/"), name = parts.pop();
  let dir = wasi.root;
  for (const part of parts) {
    if (!dir.entries.has(part)) dir.entries.set(part, directory());
    dir = dir.entries.get(part);
  }
  const bytes = typeof data === "string" ? encoder.encode(data) : data;
  dir.entries.set(name, { ...file(), data: bytes, size: bytes.length });
}

/** The bytes of the file at `path`. */
export function taken(wasi, path) {
  const node = path.split("/").reduce((dir, part) => dir.entries.get(part), wasi.root);
  return node.data.slice(0, node.size);
}

/** One array of the bytes of all of these. */
export function joined(parts) {
  const out = new Uint8Array(parts.reduce((n, x) => n + x.length, 0));
  let at = 0;
  for (const part of parts) {
    out.set(part, at);
    at += part.length;
  }
  return out;
}

/** Has room in `node` for `size` bytes, at least twice what it had. */
function grow(node, size) {
  if (size <= node.data.length) return;
  const data = new Uint8Array(Math.max(size, node.data.length * 2));
  data.set(node.data.subarray(0, node.size));
  node.data = data;
}
