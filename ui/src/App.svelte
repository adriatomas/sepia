<script lang="ts">
  import { onMount } from "svelte";
  import { flip } from "svelte/animate";
  import { backOut } from "svelte/easing";
  import { fade, fly } from "svelte/transition";
  import { call, isTauri } from "./lib/api";
  import Icon from "./lib/Icon.svelte";
  import { dur } from "./lib/motion";
  import RepoView from "./lib/RepoView.svelte";
  import { disposeTerminal } from "./lib/TerminalPanel.svelte";
  import TabBar from "./lib/TabBar.svelte";
  import Welcome from "./lib/Welcome.svelte";
  import { dismiss, toastError, toasts } from "./lib/toast.svelte";
  import type { RepoInfo } from "./lib/types";

  // Tabs: one repository (or the welcome page) each. Only the active tab is mounted,
  // so open tabs cost almost no memory; their paths are remembered between launches.
  type Tab = { id: number; repo: RepoInfo | null };
  const STORE = "gitocean.tabs";

  let tabs = $state<Tab[]>([]);
  let activeId = $state(0);
  let ready = $state(false);
  let nextId = 1;
  const closedPaths: string[] = [];

  const active = $derived(tabs.find((t) => t.id === activeId) ?? null);
  const tabInfos = $derived(tabs.map((t) => ({ id: t.id, title: t.repo?.name ?? "New tab", path: t.repo?.path })));

  function persist() {
    localStorage.setItem(STORE, JSON.stringify({
      paths: tabs.map((t) => t.repo?.path ?? null),
      active: Math.max(0, tabs.findIndex((t) => t.id === activeId)),
    }));
  }

  function newTab(repo: RepoInfo | null = null) {
    const t: Tab = { id: nextId++, repo };
    tabs.push(t);
    activeId = t.id;
    persist();
  }

  function selectTab(id: number) {
    activeId = id;
    persist();
  }

  async function closeTab(id: number) {
    const i = tabs.findIndex((t) => t.id === id);
    if (i < 0) return;
    const repo = tabs[i].repo;
    if (repo) {
      closedPaths.push(repo.path);
      call("repo.close", { repo: repo.path }).catch(() => {}); // frees its graph in the core
      disposeTerminal(repo.path); // a repo is open in one tab at most
    }
    tabs.splice(i, 1);
    if (tabs.length === 0) newTab(null);
    else if (activeId === id) activeId = tabs[Math.min(i, tabs.length - 1)].id;
    persist();
  }

  function reopenClosed() {
    const path = closedPaths.pop();
    if (path) openInNewTab(path);
  }

  /** Open a repo in the current tab (the welcome page) — or jump to it if already open. */
  async function open(path: string) {
    try {
      const info = await call<RepoInfo>("repo.open", { path });
      showRepo(info);
    } catch (e) {
      toastError(e);
    }
  }

  function showRepo(info: RepoInfo) {
    const existing = tabs.find((t) => t.repo?.path === info.path);
    if (existing && existing.id !== activeId) {
      // already open elsewhere: drop this empty tab and switch there
      if (active && !active.repo) tabs.splice(tabs.indexOf(active), 1);
      activeId = existing.id;
    } else if (active) {
      active.repo = info;
    } else newTab(info);
    persist();
  }

  async function openInNewTab(path: string) {
    try {
      const info = await call<RepoInfo>("repo.open", { path });
      const existing = tabs.find((t) => t.repo?.path === info.path);
      if (existing) activeId = existing.id;
      else newTab(info);
      persist();
    } catch (e) {
      toastError(e);
    }
  }

  async function closeRepoInTab() {
    if (!active?.repo) return;
    const path = active.repo.path;
    await call("repo.close", { repo: path }).catch(() => {});
    disposeTerminal(path);
    active.repo = null;
    persist();
  }

  function onMenu(id: string) {
    if (id === "undo" || id === "redo") {
      const el = document.activeElement as HTMLElement | null;
      const typing = !!el && (el.tagName === "INPUT" || el.tagName === "TEXTAREA" || el.isContentEditable);
      // text fields keep normal text undo; elsewhere it is the repo's undo
      if (typing) document.execCommand(id);
      else window.dispatchEvent(new CustomEvent(`gitocean:${id}`));
      return;
    }
    if (id === "toggle-terminal") {
      window.dispatchEvent(new CustomEvent("gitocean:terminal"));
      return;
    }
    if (id === "new-tab") newTab(null);
    else if (id === "close-tab" && active) closeTab(active.id);
    else if (id === "reopen-tab") reopenClosed();
  }

  function onKey(e: KeyboardEvent) {
    if (!e.metaKey) return;
    const k = e.key.toLowerCase();
    // inside the app these three come from the native menu (see main.rs)
    if (!isTauri && k === "t" && e.shiftKey) { e.preventDefault(); onMenu("reopen-tab"); }
    else if (!isTauri && k === "t") { e.preventDefault(); onMenu("new-tab"); }
    else if (!isTauri && k === "w") { e.preventDefault(); onMenu("close-tab"); }
    else if (/^[1-9]$/.test(e.key) && !e.shiftKey) {
      const t = tabs[Number(e.key) - 1];
      if (t) { e.preventDefault(); selectTab(t.id); }
    } else if (e.shiftKey && (e.key === "]" || e.key === "}" || e.key === "[" || e.key === "{")) {
      e.preventDefault();
      const i = tabs.findIndex((t) => t.id === activeId);
      const step = e.key === "]" || e.key === "}" ? 1 : -1;
      selectTab(tabs[(i + step + tabs.length) % tabs.length].id);
    }
  }

  onMount(() => {
    let unlisten: (() => void) | undefined;
    (async () => {
      try {
        const stored = JSON.parse(localStorage.getItem(STORE) ?? "null") as { paths: (string | null)[]; active: number } | null;
        const { path: lastOrArg, fromArgs } = await call<{ path: string | null; fromArgs: boolean }>("app.initialRepo");
        // saved tabs win over "last repo opened"; an explicit argument (open -a GitOcean --args …) wins over both
        const initial = fromArgs || !stored?.paths?.length ? lastOrArg : null;
        let activeIndex = stored?.active ?? 0;
        for (const p of stored?.paths ?? []) {
          if (!p) { tabs.push({ id: nextId++, repo: null }); continue; }
          try {
            tabs.push({ id: nextId++, repo: await call<RepoInfo>("repo.open", { path: p }) });
          } catch { /* repo moved or deleted: drop the tab */ }
        }
        if (initial) {
          const info = await call<RepoInfo>("repo.open", { path: initial }).catch(() => null);
          if (info) {
            const at = tabs.findIndex((t) => t.repo?.path === info.path);
            if (at >= 0) activeIndex = at;
            else { tabs.push({ id: nextId++, repo: info }); activeIndex = tabs.length - 1; }
          }
        }
        if (tabs.length === 0) tabs.push({ id: nextId++, repo: null });
        activeId = tabs[Math.min(Math.max(activeIndex, 0), tabs.length - 1)].id;
        persist();
      } catch (e) {
        toastError(e);
        if (tabs.length === 0) newTab(null);
      } finally {
        ready = true;
      }
      if (isTauri) {
        const { listen } = await import("@tauri-apps/api/event");
        unlisten = await listen<string>("menu", (e) => onMenu(e.payload));
      }
    })();
    return () => unlisten?.();
  });
</script>

<svelte:window onkeydown={onKey} />

<div class="shell">
  {#if ready}
    <TabBar tabs={tabInfos} active={activeId} onselect={selectTab} onclose={closeTab} onnew={() => newTab(null)} />
  {/if}
  <div class="content">
    {#if active?.repo}
      {#key `${active.id}:${active.repo.path}`}
        <div class="screen" in:fade={{ duration: dur(180) }}>
          <RepoView info={active.repo} onclose={closeRepoInTab} />
        </div>
      {/key}
    {:else if ready && active}
      {#key active.id}
        <div class="screen" in:fade={{ duration: dur(180) }}>
          <Welcome onopen={open} onopened={showRepo} />
        </div>
      {/key}
    {/if}
  </div>
</div>

<div class="toasts">
  {#each toasts as t (t.id)}
    <button
      class="toast {t.kind}"
      onclick={() => dismiss(t.id)}
      title="Close"
      in:fly={{ x: 40, duration: dur(260), easing: backOut }}
      out:fade={{ duration: dur(160) }}
      animate:flip={{ duration: dur(200) }}
    >
      <span class="dot"><Icon name={t.kind === "error" ? "close" : t.kind === "success" ? "check" : "commit"} size={11} /></span>
      <div class="min0">
        <div class="text">{t.text}</div>
        {#if t.detail && t.detail !== t.text}<pre class="detail">{t.detail}</pre>{/if}
      </div>
    </button>
  {/each}
</div>

<style>
  .toasts {
    position: fixed;
    right: 16px;
    bottom: 16px;
    display: flex;
    flex-direction: column;
    gap: 8px;
    z-index: 100;
    max-width: 460px;
  }
  .shell { height: 100%; display: flex; flex-direction: column; }
  .content { flex: 1; min-height: 0; position: relative; }
  .screen { height: 100%; }
  .toast {
    --tone: var(--accent);
    display: flex;
    align-items: flex-start;
    gap: 10px;
    text-align: left;
    padding: 11px 14px 11px 12px;
    border-radius: 11px;
    background: var(--toast-bg);
    border: 1px solid var(--border);
    box-shadow: var(--shadow-3), inset 3px 0 0 var(--tone);
    backdrop-filter: blur(8px);
    -webkit-backdrop-filter: blur(8px);
  }
  .toast:hover { transform: translateY(-1px); }
  .toast.error { --tone: var(--del); }
  .toast.success { --tone: var(--add); }
  .dot {
    width: 20px;
    height: 20px;
    border-radius: 50%;
    flex: none;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    color: #fff;
    background: var(--tone);
    box-shadow: 0 2px 6px color-mix(in srgb, var(--tone) 45%, transparent);
    margin-top: 1px;
  }
  .min0 { min-width: 0; }
  .text { font-weight: 650; }
  .detail {
    margin: 6px 0 0;
    font: 11.5px/1.4 var(--mono);
    white-space: pre-wrap;
    color: var(--text-2);
    max-height: 160px;
    overflow: auto;
  }
</style>
