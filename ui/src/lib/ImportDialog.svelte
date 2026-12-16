<script lang="ts">
  import { onMount } from "svelte";
  import { call, isTauri, pickFolder } from "./api";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import { toast, toastError } from "./toast.svelte";
  import type { FoundRepo } from "./types";

  let { onclose, onimported }: { onclose: () => void; onimported: () => void } = $props();

  type Source = "gitkraken" | "folder";
  let source = $state<Source>("folder");
  let gkFound = $state(false);
  let gkRepos = $state<FoundRepo[]>([]);
  let root = $state("");
  let scanned = $state<FoundRepo[] | null>(null);
  let scanning = $state(false);
  let busy = $state(false);
  let filter = $state("");
  let selected = $state(new Set<string>());

  const list = $derived(source === "gitkraken" ? gkRepos : (scanned ?? []));
  const visible = $derived(
    list.filter((r) => !filter || r.name.toLowerCase().includes(filter.toLowerCase()) || r.path.toLowerCase().includes(filter.toLowerCase())),
  );
  const importable = $derived(list.filter((r) => !r.known));
  const chosen = $derived(importable.filter((r) => selected.has(r.path)));

  function selectAll(repos: FoundRepo[]) {
    selected = new Set(repos.filter((r) => !r.known).map((r) => r.path));
  }

  function toggle(path: string) {
    const next = new Set(selected);
    if (next.has(path)) next.delete(path);
    else next.add(path);
    selected = next;
  }

  async function scan(dir = root) {
    if (!dir) return;
    scanning = true;
    try {
      scanned = await call<FoundRepo[]>("app.scanRepos", { root: dir, depth: 4 });
      selectAll(scanned);
    } catch (e) {
      toastError(e);
    } finally {
      scanning = false;
    }
  }

  async function chooseFolder() {
    const p = await pickFolder();
    if (p) {
      root = p;
      await scan(p);
    }
  }

  function switchTo(s: Source) {
    source = s;
    filter = "";
    selectAll(s === "gitkraken" ? gkRepos : (scanned ?? []));
  }

  async function importSelected() {
    if (!chosen.length) return;
    busy = true;
    try {
      const res = await call<{ added: number; skipped: string[] }>("app.addRepos", { paths: chosen.map((r) => r.path) });
      toast("success", `${res.added} ${res.added === 1 ? "repository imported" : "repositories imported"}`);
      onimported();
      onclose();
    } catch (e) {
      toastError(e);
    } finally {
      busy = false;
    }
  }

  onMount(async () => {
    try {
      const [gk, defaults] = await Promise.all([
        call<{ found: boolean; repos: FoundRepo[] }>("app.gitkrakenRepos"),
        call<{ parent: string }>("app.cloneDefaults"),
      ]);
      gkFound = gk.found && gk.repos.length > 0;
      gkRepos = gk.repos;
      root = defaults.parent;
      if (gkFound) switchTo("gitkraken");
      else await scan(root);
    } catch (e) {
      toastError(e);
    }
  });
</script>

<Modal title="Import repositories" width={620} closable={!busy} {onclose}>
  <div class="sources" role="tablist">
    <button role="tab" class="ghost src" class:on={source === "gitkraken"} aria-selected={source === "gitkraken"} disabled={!gkFound} onclick={() => switchTo("gitkraken")}
      title={gkFound ? "Repositories GitKraken knows about on this Mac" : "~/.gitkraken not found"}>
      From GitKraken {#if gkFound}<span class="count">{gkRepos.length}</span>{/if}
    </button>
    <button role="tab" class="ghost src" class:on={source === "folder"} aria-selected={source === "folder"} onclick={() => switchTo("folder")}>
      Scan a folder
    </button>
  </div>

  {#if source === "folder"}
    <form class="scan" onsubmit={(e) => { e.preventDefault(); scan(); }}>
      <input bind:value={root} placeholder="/Users/…/apps" spellcheck="false" />
      {#if isTauri}<button type="button" onclick={chooseFolder} disabled={scanning}><Icon name="folder" /> Choose…</button>{/if}
      <button type="submit" disabled={scanning || !root}>{scanning ? "Searching…" : "Find repositories"}</button>
    </form>
  {:else}
    <p class="note faint">List read from <span class="mono">~/.gitkraken</span> (repository paths only, nothing else).</p>
  {/if}

  {#if list.length > 6}
    <div class="filter"><Icon name="search" size={12} /><input bind:value={filter} placeholder="Filter" /></div>
  {/if}

  <div class="list">
    {#if scanning}
      <div class="empty faint">Searching for repositories…</div>
    {:else if list.length === 0}
      <div class="empty faint">{source === "folder" && scanned ? "No repositories in that folder (searched 4 levels deep)." : "Nothing to show."}</div>
    {:else}
      {#each visible as r (r.path)}
        <label class="repo" class:known={r.known}>
          <input type="checkbox" checked={r.known || selected.has(r.path)} disabled={r.known} onchange={() => toggle(r.path)} />
          <span class="text">
            <strong class="ellipsis">{r.name}</strong>
            <span class="faint ellipsis mono">{r.path}</span>
          </span>
          {#if r.known}<span class="tag">already added</span>{/if}
        </label>
      {/each}
    {/if}
  </div>

  <div class="actions">
    {#if importable.length > 1}
      <button class="ghost link" onclick={() => (chosen.length === importable.length ? (selected = new Set()) : selectAll(list))}>
        {chosen.length === importable.length ? "Select none" : "Select all"}
      </button>
    {/if}
    <span class="spacer"></span>
    <button onclick={onclose} disabled={busy}>Cancel</button>
    <button class="primary" disabled={busy || chosen.length === 0} onclick={importSelected}>
      {busy ? "Importing…" : `Import ${chosen.length || ""}`}
    </button>
  </div>
</Modal>

<style>
  .sources { display: flex; gap: 4px; padding: 3px; background: var(--bg-3); border-radius: 10px; box-shadow: var(--shadow-inset); margin-bottom: 12px; }
  .src { flex: 1; border-radius: 8px; padding: 6px; font-weight: 600; font-size: 12.5px; }
  .src.on { background: var(--bg); box-shadow: var(--shadow-1); color: var(--accent-ink); }
  .count { font-size: 11px; font-weight: 600; background: var(--bg-sel); color: var(--accent-ink); border-radius: 8px; padding: 0 6px; margin-left: 4px; }
  .scan { display: flex; gap: 8px; margin-bottom: 10px; }
  .scan input { flex: 1; min-width: 0; }
  .scan button { display: inline-flex; align-items: center; gap: 6px; white-space: nowrap; }
  .note { font-size: 12px; margin: 0 0 10px; }
  .filter { display: flex; align-items: center; gap: 6px; color: var(--text-3); margin-bottom: 8px; }
  .filter input { flex: 1; padding: 4px 8px; font-size: 12px; }
  .list {
    max-height: 320px;
    min-height: 120px;
    overflow: auto;
    border: 1px solid var(--border);
    border-radius: 10px;
    background: var(--bg);
    box-shadow: var(--shadow-inset);
    padding: 4px;
  }
  .repo { display: flex; align-items: center; gap: 10px; padding: 6px 8px; border-radius: 7px; cursor: pointer; }
  .repo:hover { background: var(--bg-hover); }
  .repo.known { opacity: 0.6; cursor: default; }
  .repo input { accent-color: var(--accent); width: 15px; height: 15px; flex: none; }
  .text { display: flex; flex-direction: column; min-width: 0; flex: 1; }
  .text span { font-size: 11px; }
  .tag { font-size: 10.5px; color: var(--text-3); background: var(--bg-3); border-radius: 6px; padding: 1px 6px; flex: none; }
  .empty { padding: 24px; text-align: center; font-size: 12.5px; }
  .actions { display: flex; align-items: center; gap: 8px; margin-top: 14px; }
  .spacer { flex: 1; }
  .link { color: var(--accent-ink); font-size: 12px; }
</style>
