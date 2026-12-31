// nomi.d.ts, written by `nomi build --web` for PROGRAM: the types of nomi.js's
// API, with a typed `call` for each exported function.

/** A program `load` started, whose exported functions a page calls. */
export interface NomiProgram {
  /** Calls an exported function. Rejects with the Nomi diagnostic when it fails; the program stays loaded. */
  call(name: string, ...args: unknown[]): Promise<unknown>;
  /** The exported functions, with their Nomi signatures. */
  exports(): Promise<NomiExport[]>;
  /** Stops the program's worker. Pending calls reject. */
  close(): void;
}

export interface NomiExport {
  name: string;
  params: { name: string; type: string }[];
  /** The result type as Nomi writes it, or "" for a Unit result. */
  result: string;
  /** The declaration without `export fn`: "guess(game: Game, letter: String) -> Game". */
  signature: string;
}

export interface NomiLoadOptions {
  /** Startup.args. */
  args?: string[];
  /** Startup.env; NOMI_COLOR=never unless set here. */
  env?: Record<string, string>;
  /** Output as written; default console.log per line. */
  stdout?: (text: string) => void;
  /** Default console.error per line. */
  stderr?: (text: string) => void;
  /** The folder Locale.load fetches <tag>.nomil from; default locales/ beside the module. */
  locales?: string | URL;
}

export interface NomiRunOptions extends NomiLoadOptions {
  stdin?: string | (() => Promise<string | null> | string | null);
  timeoutMs?: number;
  signal?: AbortSignal;
  worker?: boolean;
  /** The files the program's in-memory file system starts with, by path from its working directory. */
  files?: Record<string, string | Uint8Array>;
  /** A canvas the program's std::canvas draws on, transferred to its worker. A canvas is handed over once, so each run takes a new one. */
  canvas?: HTMLCanvasElement;
  /** Closes the canvas: the program's next canvas.next_input answers None. */
  stop?: AbortSignal;
}

export interface NomiRunResult {
  exitCode: number;
  fatal?: string;
  /** Every file in the program's file system when it ended, by path; absent when it was stopped. */
  files?: Record<string, Uint8Array>;
}

/** Starts the program at url in a worker, runs its main when it has one, and resolves when its exported functions can be called. */
export function load(url: string | URL, options?: NomiLoadOptions): Promise<NomiProgram>;

/** Runs the program at url to its end. */
export function run(url: string | URL, options?: NomiRunOptions): Promise<NomiRunResult>;

/** Mounts a terminal on el and runs the program its data-nomi-program names, drawing on a <canvas> inside el when it holds one. */
export function mount(el: Element, url?: string): void;
