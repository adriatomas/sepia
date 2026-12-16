<script lang="ts">
  import { onMount } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { fly, scale } from "svelte/transition";
  import { call, isTauri, pickFolder } from "./api";
  import { APP_NAME, STAGE, TAGLINE, logoFor } from "./brand";
  import CloneDialog from "./CloneDialog.svelte";
  import ImportDialog from "./ImportDialog.svelte";
  import ThemeToggle from "./ThemeToggle.svelte";
  import { dur } from "./motion";
  import Icon from "./Icon.svelte";
  import { toastError } from "./toast.svelte";
  import type { RecentRepo, RepoInfo } from "./types";

  let { onopen, onopened }: { onopen: (path: string) => void; onopened: (info: RepoInfo) => void } = $props();

  let library = $state<RecentRepo[]>([]);
  let path = $state("");
  let filter = $state("");
  let dialog = $state<"clone" | "import" | null>(null);

  // opened repos first (most recent first), then imported-but-never-opened by name
  const sorted = $derived(
    [...library].sort((a, b) =>
      a.openedAt || b.openedAt ? b.openedAt - a.openedAt : a.name.localeCompare(b.name, "en", { sensitivity: "base" }),
    ),
  );
  const visible = $derived(
    sorted.filter((r) => !filter || r.name.toLowerCase().includes(filter.toLowerCase()) || r.path.toLowerCase().includes(filter.toLowerCase())),
  );

  async function load() {
    try {
      library = await call<RecentRepo[]>("app.recentRepos");
    } catch (e) {
      toastError(e);
    }
  }

  async function browse() {
    const p = await pickFolder();
    if (p) onopen(p);
  }

  async function forget(p: string) {
    await call("app.forgetRepo", { path: p }).catch(toastError);
    load();
  }

  function onFilterKey(e: KeyboardEvent) {
    if (e.key === "Enter" && visible[0]) onopen(visible[0].path);
  }

  onMount(load);
</script>

{#if dialog === "clone"}
  <CloneDialog onclose={() => (dialog = null)} oncloned={(info) => { dialog = null; onopened(info); }} />
{:else if dialog === "import"}
  <ImportDialog onclose={() => (dialog = null)} onimported={load} />
{/if}

<div class="welcome" data-tauri-drag-region>
  <div class="corner"><ThemeToggle /></div>
  <div class="card" in:scale={{ start: 0.96, duration: dur(320), easing: cubicOut }}>
    <div class="brand">
      <img class="logo" src={logoFor()} width="64" height="64" alt="" />
      <div>
        <h1>{APP_NAME} <span class="stage" title="GitOcean is in beta: expect rough edges, and please report bugs">{STAGE}</span></h1>
        <div class="faint">{TAGLINE}</div>
      </div>
    </div>

    <div class="actions">
      <button class="primary action" onclick={browse}><Icon name="folder" /> Open…</button>
      <button class="action" onclick={() => (dialog = "clone")}><Icon name="down" /> Clone…</button>
      <button class="action" onclick={() => (dialog = "import")}><Icon name="plus" /> Import…</button>
    </div>
    {#if !isTauri}
      <form class="path" onsubmit={(e) => { e.preventDefault(); if (path.trim()) onopen(path.trim()); }}>
        <input placeholder="/path/to/repository" bind:value={path} />
        <button type="submit">Open</button>
      </form>
    {/if}

    {#if library.length}
      <div class="lib-head">
        <h3>Repositories <span class="n">{library.length}</span></h3>
        {#if library.length > 6}
          <div class="filter"><Icon name="search" size={12} /><input bind:value={filter} placeholder="Search" onkeydown={onFilterKey} /></div>
        {/if}
      </div>
      <ul>
        {#each visible as r, i (r.path)}
          <li in:fly={{ y: 8, delay: dur(Math.min(i, 12) * 35 + 100), duration: dur(240), easing: cubicOut }}>
            <button class="ghost item" onclick={() => onopen(r.path)} title={r.path}>
              <span class="top"><strong>{r.name}</strong>{#if !r.openedAt}<span class="new">imported</span>{/if}</span>
              <span class="faint ellipsis">{r.path}</span>
            </button>
            <button class="ghost x" title="Remove from list (nothing is deleted from disk)" onclick={() => forget(r.path)}><Icon name="close" size={12} /></button>
          </li>
        {/each}
        {#if visible.length === 0}<li class="none faint">No repositories match “{filter}”</li>{/if}
      </ul>
    {:else}
      <p class="empty faint">
        Open a folder containing a repository, clone one from a URL or import the ones you already have
        (from GitKraken or by scanning a folder such as <span class="mono">~/apps</span>).
      </p>
    {/if}
  </div>
</div>

<style>
  .welcome {
    position: relative;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    background:
      radial-gradient(900px 520px at 20% 0%, color-mix(in srgb, var(--accent) 13%, transparent), transparent 60%),
      radial-gradient(800px 480px at 100% 100%, var(--glow-b), transparent 60%),
      var(--app-bg);
  }
  .card {
    width: 560px;
    max-width: 92vw;
    max-height: 90vh;
    display: flex;
    flex-direction: column;
    gap: 14px;
    padding: 30px 30px 22px;
    background: linear-gradient(180deg, var(--card-top), var(--card-bottom));
    border: 1px solid rgba(var(--shadow-rgb), 0.05);
    border-radius: 18px;
    box-shadow: var(--shadow-3);
  }
  .corner { position: absolute; top: 10px; right: 12px; }
  .brand { display: flex; align-items: center; gap: 16px; margin-bottom: 8px; }
  .logo { filter: drop-shadow(0 6px 14px color-mix(in srgb, var(--accent) 22%, transparent)); animation: float 6s ease-in-out infinite; }
  @keyframes float { 50% { transform: translateY(-3px); } }
  h1 { margin: 0; font-size: 28px; letter-spacing: -0.02em; font-weight: 750; }
  .actions { display: grid; grid-template-columns: 1.3fr 1fr 1fr; gap: 8px; }
  .action { padding: 10px; font-weight: 650; display: inline-flex; align-items: center; justify-content: center; gap: 8px; border-radius: 9px; }
  .path { display: flex; gap: 8px; }
  .path input { flex: 1; }
  .lib-head { display: flex; align-items: center; justify-content: space-between; gap: 12px; margin-top: 10px; }
  h3 { margin: 0; font-size: 10.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.07em; color: var(--text-3); }
  .n { font-weight: 600; background: var(--bg-3); border-radius: 8px; padding: 0 6px; margin-left: 4px; letter-spacing: 0; }
  .filter { display: flex; align-items: center; gap: 6px; color: var(--text-3); }
  .filter input { width: 180px; padding: 4px 9px; font-size: 12px; border-radius: 14px; }
  ul { list-style: none; margin: 0 -8px; padding: 0; overflow-y: auto; min-height: 0; flex: 1; }
  li { display: flex; align-items: center; border-radius: 9px; transition: background-color 0.12s; }
  li:hover { background: var(--bg-hover); }
  li.none { padding: 14px 12px; font-size: 12.5px; }
  li.none:hover { background: none; }
  .item { flex: 1; min-width: 0; display: flex; flex-direction: column; align-items: flex-start; gap: 1px; text-align: left; padding: 8px 12px; }
  .item:hover { background: transparent !important; }
  .item > span { max-width: 100%; font-size: 12px; }
  .top { display: flex; align-items: center; gap: 8px; font-size: 13px !important; }
  .new { font-size: 10px; color: var(--accent-ink); background: var(--bg-sel); border-radius: 6px; padding: 0 6px; }
  .x { opacity: 0; transition: opacity 0.15s; margin-right: 4px; }
  li:hover .x { opacity: 1; }
  .empty { font-size: 12.5px; line-height: 1.55; margin: 4px 0 0; }
  .stage {
    display: inline-block;
    vertical-align: middle;
    margin-left: 6px;
    padding: 1px 8px;
    border-radius: 9px;
    font-size: 11px;
    font-weight: 700;
    letter-spacing: 0.06em;
    text-transform: uppercase;
    color: #fff;
    background: linear-gradient(135deg, #e08a1e, #d9631e);
    box-shadow: 0 1px 4px rgba(var(--shadow-rgb), 0.18);
  }
</style>
