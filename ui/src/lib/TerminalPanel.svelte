<script module lang="ts">
  // Shells outlive the panel: App mounts only the active tab, so each repo's
  // xterm + shell lives here and is re-attached when its tab comes back. App
  // calls disposeTerminal() when the last tab showing that repo goes away.
  import type { Terminal as XTerm, ITheme } from "@xterm/xterm";
  import type { FitAddon } from "@xterm/addon-fit";
  import { openTerminal, type TermHandle } from "./api";

  interface Live {
    path: string;
    term: XTerm;
    fit: FitAddon;
    session: TermHandle | null;
    shell: string;
    exited: boolean;
    /** the mounted panel showing it, if any */
    notify: (() => void) | null;
  }

  const lives = new Map<string, Live>();
  const shown = new Map<string, boolean>();

  /** Whether the panel was open the last time this repo was on screen. */
  export const terminalWasOpen = (path: string) => shown.get(path) ?? false;

  export function disposeTerminal(path: string) {
    shown.delete(path);
    const l = lives.get(path);
    if (!l) return;
    lives.delete(path);
    l.session?.dispose();
    l.term.dispose();
  }

  async function startShell(l: Live) {
    l.exited = false;
    l.notify?.();
    const s = await openTerminal(l.path, l.term.cols, l.term.rows, (ev) => {
      if (ev.kind === "output") {
        l.term.write(ev.data);
        return;
      }
      l.exited = true;
      l.session = null;
      const how = ev.code ? ` with code ${ev.code}` : "";
      l.term.write(`\r\n\x1b[2m[process exited${how} · press Return to open a new shell]\x1b[0m\r\n`);
      l.notify?.();
    });
    if (lives.get(l.path) !== l) {
      s.dispose(); // the tab was closed while the shell was starting
      return;
    }
    l.session = s;
    l.shell = s.shell;
    l.notify?.();
  }

  async function restartShell(l: Live) {
    l.session?.dispose();
    l.session = null;
    l.term.reset();
    await startShell(l);
  }

  async function createLive(path: string, host: HTMLElement, theme: ITheme): Promise<Live> {
    const [{ Terminal }, { FitAddon }] = await Promise.all([
      import("@xterm/xterm"),
      import("@xterm/addon-fit"),
      import("@xterm/xterm/css/xterm.css"),
    ]);
    const css = getComputedStyle(document.documentElement);
    const term = new Terminal({
      fontFamily: css.getPropertyValue("--mono").trim() || "Menlo, monospace",
      fontSize: 12.5,
      lineHeight: 1.18,
      cursorBlink: true,
      scrollback: 5000,
      // Option stays Option: Spanish layouts type @ # [ ] { } | with it
      macOptionIsMeta: false,
      theme,
    });
    const fit = new FitAddon();
    term.loadAddon(fit);
    term.open(host);
    const l: Live = { path, term, fit, session: null, shell: "terminal", exited: false, notify: null };
    term.attachCustomKeyEventHandler((e) => {
      if (e.type !== "keydown" || !e.metaKey) return true;
      if (e.code === "KeyK") {
        term.clear(); // like Terminal.app (and not the app's ⌘K)
        e.preventDefault();
        e.stopPropagation();
        return false;
      }
      // app shortcuts (⌥⌘T, ⌘T, ⌘W, ⌘J, ⌘Z, ⌘L, ⌘B, ⌘1…9) go to the window, not the shell
      return !["KeyJ", "KeyT", "KeyW", "KeyZ", "KeyL", "KeyB"].includes(e.code) && !/^Digit[1-9]$/.test(e.code);
    });
    term.onData((d) => {
      if (l.exited) {
        if (d === "\r") restartShell(l);
        return;
      }
      l.session?.write(d);
    });
    lives.set(path, l);
    return l;
  }
</script>

<script lang="ts">
  import { onDestroy, tick, untrack } from "svelte";
  import Icon from "./Icon.svelte";
  import { theme } from "./theme.svelte";

  let {
    repoPath,
    visible,
    height = $bindable(260),
    onhide,
  }: {
    repoPath: string;
    visible: boolean;
    height?: number;
    onhide: () => void;
  } = $props();

  let host: HTMLDivElement;
  let panel: HTMLDivElement;
  let live: Live | null = null;
  let shell = $state("terminal");
  let exited = $state(false);
  let starting = false;
  let failed = $state<string | null>(null);

  // ANSI palettes tuned for the beige ("sand") and navy ("abyss") themes
  const ANSI = {
    light: {
      black: "#3b3a36", red: "#c0392f", green: "#3f7d2f", yellow: "#9a6a12", blue: "#2f68a6", magenta: "#8e4a9c", cyan: "#21808a", white: "#8f8a80",
      brightBlack: "#6d6a62", brightRed: "#d9534a", brightGreen: "#56973f", brightYellow: "#b5831f", brightBlue: "#4a85c4", brightMagenta: "#a862b6", brightCyan: "#2f9aa4", brightWhite: "#b9b4a8",
    },
    dark: {
      black: "#1b2433", red: "#ff6b7a", green: "#5fd39a", yellow: "#f3c969", blue: "#6aa8ff", magenta: "#c792ea", cyan: "#5fd7e6", white: "#c9d4e5",
      brightBlack: "#5b6b84", brightRed: "#ff8a96", brightGreen: "#7fe3b0", brightYellow: "#f7d88a", brightBlue: "#8cbcff", brightMagenta: "#d6aaf2", brightCyan: "#86e5f0", brightWhite: "#eef3fa",
    },
  };

  function xtermTheme(): ITheme {
    const css = getComputedStyle(document.documentElement);
    const v = (n: string) => css.getPropertyValue(n).trim();
    return {
      background: v("--bg-2") || v("--bg"),
      foreground: v("--text"),
      cursor: v("--accent"),
      cursorAccent: v("--bg"),
      selectionBackground: `color-mix(in srgb, ${v("--accent")} 30%, transparent)`,
      ...ANSI[theme.resolved],
    };
  }

  function sync() {
    if (!live) return;
    shell = live.shell;
    exited = live.exited;
  }

  async function attach() {
    starting = true;
    failed = null;
    try {
      const existing = lives.get(repoPath);
      if (existing) {
        live = existing;
        if (existing.term.element && existing.term.element.parentElement !== host) host.appendChild(existing.term.element);
        existing.term.options.theme = xtermTheme();
      } else {
        live = await createLive(repoPath, host, xtermTheme());
      }
      live.notify = sync;
      sync();
      await tick();
      fitNow();
      if (!live.session && !live.exited) await startShell(live);
      live.term.focus();
    } catch (e) {
      failed = e instanceof Error ? e.message : String(e);
    } finally {
      starting = false;
    }
  }

  function fitNow() {
    if (!live || !host || host.clientWidth < 20 || host.clientHeight < 20) return;
    const before = `${live.term.cols}x${live.term.rows}`;
    live.fit.fit();
    if (live.session && before !== `${live.term.cols}x${live.term.rows}`) live.session.resize(live.term.cols, live.term.rows);
  }

  // attach on first show; refit + focus every time the panel is shown again
  $effect(() => {
    const v = visible;
    untrack(() => {
      shown.set(repoPath, v);
      if (!v) return;
      if (!live && !starting) attach();
      else tick().then(() => {
        fitNow();
        live?.term.focus();
      });
    });
  });

  // follow the app theme
  $effect(() => {
    theme.resolved;
    untrack(() => {
      if (live) live.term.options.theme = xtermTheme();
    });
  });

  $effect(() => {
    if (!host) return;
    const ro = new ResizeObserver(() => fitNow());
    ro.observe(host);
    return () => ro.disconnect();
  });

  // drag the top edge to resize
  function startResize(e: PointerEvent) {
    e.preventDefault();
    const startY = e.clientY;
    const startH = height;
    const max = Math.max(160, (panel.parentElement?.clientHeight ?? 600) - 120);
    const move = (ev: PointerEvent) => (height = Math.round(Math.min(max, Math.max(120, startH + startY - ev.clientY))));
    const up = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", up);
      localStorage.setItem("gitocean.termHeight", String(height));
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", up);
  }

  onDestroy(() => {
    // keep the shell running: only detach this view
    if (live) live.notify = null;
  });
</script>

<div class="term-dock" class:hidden={!visible} bind:this={panel} style:height="{height}px">
  <!-- svelte-ignore a11y_no_static_element_interactions -->
  <div class="grip" onpointerdown={startResize} title="Drag to resize"></div>
  <div class="bar">
    <Icon name="terminal" />
    <span class="title">{shell}</span>
    <span class="where faint" title={repoPath}>{repoPath.replace(/^\/Users\/[^/]+/, "~")}</span>
    <span class="grow"></span>
    {#if exited}
      <button class="ghost" onclick={() => live && restartShell(live)} title="Open a new shell"><Icon name="refresh" /> Restart</button>
    {/if}
    <button class="ghost" onclick={() => live?.term.clear()} title="Clear (⌘K)" aria-label="Clear"><Icon name="clear" /></button>
    <button class="ghost" onclick={onhide} title="Hide (⌥⌘T) — the shell keeps running" aria-label="Hide terminal"><Icon name="close" /></button>
  </div>
  {#if failed}
    <div class="fail">Couldn't open the terminal: {failed}</div>
  {/if}
  <div class="host" bind:this={host}></div>
</div>

<style>
  .term-dock {
    position: absolute;
    left: 0;
    right: 0;
    bottom: 0;
    z-index: 5;
    display: flex;
    flex-direction: column;
    background: var(--bg-2);
    border-top: 1px solid var(--border-strong);
    box-shadow: 0 -6px 18px rgba(var(--shadow-rgb), 0.1);
  }
  .term-dock.hidden { display: none; }
  .grip {
    position: absolute;
    top: -4px;
    left: 0;
    right: 0;
    height: 8px;
    cursor: ns-resize;
    z-index: 2;
  }
  .bar {
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    padding: 0 6px 0 12px;
    font-size: 12px;
    color: var(--text-2);
    border-bottom: 1px solid var(--border);
    flex-shrink: 0;
  }
  .title { font-weight: 600; color: var(--text); }
  .where { font-family: var(--mono); font-size: 11px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; min-width: 0; }
  .grow { flex: 1; }
  .bar button { padding: 3px 7px; display: inline-flex; align-items: center; gap: 5px; font-size: 11.5px; }
  .host { flex: 1; min-height: 0; padding: 6px 4px 4px 10px; }
  .fail { padding: 10px 12px; color: var(--del); font-size: 12px; }
  .host :global(.xterm) { height: 100%; }
  .host :global(.xterm-viewport) { background: transparent !important; }
</style>
