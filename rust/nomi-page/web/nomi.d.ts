// nomi.d.ts, written by `nomi build --web`: the types of nomi.js's API.

export interface NomiRunOptions {
  /** Startup.args. */
  args?: string[];
  /** Startup.env; NOMI_COLOR=never unless set here. */
  env?: Record<string, string>;
  /** Output as written; default console.log per line. */
  stdout?: (text: string) => void;
  /** Default console.error per line. */
  stderr?: (text: string) => void;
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

/** Runs the program at url to its end. */
export function run(url: string | URL, options?: NomiRunOptions): Promise<NomiRunResult>;

/** Mounts a terminal on el and runs the program its data-nomi-program names, drawing on a <canvas> inside el when it holds one. */
export function mount(el: Element, url?: string): void;
