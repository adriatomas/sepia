// Single RPC entry point. Inside Tauri it uses `invoke("rpc")`; in a plain browser
// (development) it posts to tools/devbridge through the Vite proxy.

export const isTauri = typeof window !== "undefined" && "__TAURI_INTERNALS__" in window;

export interface RpcErrorPayload { code: string; message: string; detail?: string; files?: string[] }

export class RpcError extends Error {
  code: string;
  detail?: string;
  /** For `local_changes`: files git refused to overwrite. */
  files?: string[];
  constructor(p: RpcErrorPayload) {
    super(p.message);
    this.code = p.code;
    this.detail = p.detail;
    this.files = p.files;
  }
}

type Envelope = { ok: unknown } | { error: RpcErrorPayload };

export async function call<T>(method: string, params: Record<string, unknown> = {}): Promise<T> {
  let res: Envelope;
  if (isTauri) {
    const { invoke } = await import("@tauri-apps/api/core");
    res = await invoke<Envelope>("rpc", { method, params });
  } else {
    const r = await fetch("/rpc", {
      method: "POST",
      headers: { "content-type": "application/json" },
      body: JSON.stringify({ method, params }),
    });
    res = (await r.json()) as Envelope;
  }
  if ("error" in res) throw new RpcError(res.error);
  return res.ok as T;
}

/** Start watching `path`. Browser mode has no watcher. */
export async function watchRepo(path: string): Promise<void> {
  if (!isTauri) return;
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("watch_repo", { path, unwatch: null });
}

/** Stop watching `path` — unless another tab has started watching its own repo since. */
export async function unwatchRepo(path: string): Promise<void> {
  if (!isTauri) return;
  const { invoke } = await import("@tauri-apps/api/core");
  await invoke("watch_repo", { path: null, unwatch: path });
}

/**
 * Subscribe to working-tree / ref changes: the file watcher (native app) and,
 * as a safety net, every time the window comes back to the front (like GitKraken).
 * Returns an unsubscribe function.
 */
export async function onRepoChanged(cb: () => void): Promise<() => void> {
  let last = 0;
  const onFront = () => {
    if (Date.now() - last < 800) return;
    last = Date.now();
    cb();
  };
  const onVisible = () => document.visibilityState === "visible" && onFront();
  window.addEventListener("focus", onFront);
  document.addEventListener("visibilitychange", onVisible);
  let stopWatcher = () => {};
  if (isTauri) {
    const { listen } = await import("@tauri-apps/api/event");
    stopWatcher = await listen("repo-changed", () => cb());
  }
  return () => {
    stopWatcher();
    window.removeEventListener("focus", onFront);
    document.removeEventListener("visibilitychange", onVisible);
  };
}

/** Progress lines of long operations (clone). Only the native app emits them. */
export async function onProgress(cb: (op: string, line: string) => void): Promise<() => void> {
  if (!isTauri) return () => {};
  const { listen } = await import("@tauri-apps/api/event");
  return listen<{ op: string; line: string }>("op-progress", (e) => cb(e.payload.op, e.payload.line));
}

/** Ask where to save a file (native save panel; a prompt in the browser). */
export async function pickSavePath(defaultName: string): Promise<string | null> {
  if (isTauri) {
    const { save } = await import("@tauri-apps/plugin-dialog");
    return (await save({ defaultPath: defaultName, title: "Save patch" })) ?? null;
  }
  return window.prompt("File path:", `/tmp/${defaultName}`);
}

export async function copyText(text: string): Promise<boolean> {
  try {
    await navigator.clipboard.writeText(text);
    return true;
  } catch {
    return false;
  }
}

export async function pickFolder(): Promise<string | null> {
  if (isTauri) {
    const { open } = await import("@tauri-apps/plugin-dialog");
    const res = await open({ directory: true, multiple: false, title: "Open repository" });
    return typeof res === "string" ? res : null;
  }
  return window.prompt("Repository path:");
}

// ---- integrated terminal

export type TermEvent = { kind: "output"; id: number; data: string } | { kind: "exit"; id: number; code: number | null };

export interface TermHandle {
  id: number;
  shell: string;
  /** Send keystrokes / pasted text (in order, coalesced while a write is in flight). */
  write: (data: string) => void;
  resize: (cols: number, rows: number) => void;
  /** Stop listening and kill the shell. */
  dispose: () => void;
}

/** Open a shell in `cwd`. Events for it go to `cb`, from the very first prompt. */
export async function openTerminal(cwd: string, cols: number, rows: number, cb: (e: TermEvent) => void): Promise<TermHandle> {
  let id: number | null = null;
  let stop = () => {};
  if (isTauri) {
    // listen before opening so the first prompt is not lost
    const early: TermEvent[] = [];
    const { listen } = await import("@tauri-apps/api/event");
    stop = await listen<TermEvent>("term", (e) => {
      if (id === null) early.push(e.payload);
      else if (e.payload.id === id) cb(e.payload);
    });
    const r = await call<{ id: number; shell: string }>("term.open", { cwd, cols, rows }).catch((e) => {
      stop();
      throw e;
    });
    id = r.id;
    early.filter((e) => e.id === r.id).forEach(cb);
    return handle(r.id, r.shell, stop);
  }
  const r = await call<{ id: number; shell: string }>("term.open", { cwd, cols, rows });
  id = r.id;
  let polling = true;
  stop = () => (polling = false);
  (async () => {
    while (polling) {
      try {
        const p = await call<{ data: string; exit: boolean; code: number | null }>("term.poll", { id: r.id });
        if (!polling) break;
        if (p.data) cb({ kind: "output", id: r.id, data: p.data });
        if (p.exit) {
          cb({ kind: "exit", id: r.id, code: p.code });
          break;
        }
      } catch {
        await new Promise((ok) => setTimeout(ok, 800));
      }
    }
  })();
  return handle(r.id, r.shell, () => stop());
}

function handle(id: number, shell: string, stop: () => void): TermHandle {
  let outbox = "";
  let flushing = false;
  async function flush() {
    flushing = true;
    while (outbox) {
      const data = outbox;
      outbox = "";
      await call("term.write", { id, data }).catch(() => {});
    }
    flushing = false;
  }
  let sizeTimer: ReturnType<typeof setTimeout> | undefined;
  return {
    id,
    shell,
    write(data) {
      outbox += data;
      if (!flushing) flush();
    },
    resize(cols, rows) {
      clearTimeout(sizeTimer);
      sizeTimer = setTimeout(() => call("term.resize", { id, cols, rows }).catch(() => {}), 60);
    },
    dispose() {
      stop();
      call("term.close", { id }).catch(() => {});
    },
  };
}

/** Open an https link in the default browser (the app never navigates away). */
export async function openExternal(url: string): Promise<void> {
  if (!/^https:\/\//i.test(url)) return;
  if (isTauri) {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("open_external", { url });
  } else window.open(url, "_blank", "noopener");
}
