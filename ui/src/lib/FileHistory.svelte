<script lang="ts">
  // Commits that touched one file (following renames), with the file's diff in each.
  import { call } from "./api";
  import DiffView from "./DiffView.svelte";
  import { initials, personColor, shortDate, STATUS_LABEL } from "./format";
  import Icon from "./Icon.svelte";
  import { toastError } from "./toast.svelte";
  import type { FileCommit } from "./types";

  let {
    repoPath,
    path,
    onclose,
    onreveal,
    onblame,
  }: {
    repoPath: string;
    path: string;
    onclose: () => void;
    onreveal: (sha: string) => void;
    onblame: (path: string, sha?: string) => void;
  } = $props();

  let commits = $state<FileCommit[] | null>(null);
  let current = $state<FileCommit | null>(null);

  $effect(() => {
    const p = path;
    let cancelled = false;
    commits = null;
    call<FileCommit[]>("repo.fileHistory", { repo: repoPath, path: p })
      .then((c) => {
        if (cancelled) return;
        commits = c;
        current = c[0] ?? null;
      })
      .catch((e) => !cancelled && toastError(e));
    return () => { cancelled = true; };
  });

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape") onclose();
    if (!commits || !current || (e.key !== "ArrowDown" && e.key !== "ArrowUp")) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA")) return;
    e.preventDefault();
    const i = commits.indexOf(current) + (e.key === "ArrowDown" ? 1 : -1);
    if (i >= 0 && i < commits.length) current = commits[i];
  }
</script>

<svelte:window onkeydown={onKey} />

<section class="history">
  <header>
    <Icon name="commit" />
    <div class="title min0">
      <div class="path ellipsis selectable">{path}</div>
      <div class="sub faint">File history{commits ? ` · ${commits.length} ${commits.length === 1 ? "commit" : "commits"}` : ""} (follows renames)</div>
    </div>
    <button class="ghost tool" onclick={() => onblame(path)}><Icon name="search" /> Blame</button>
    <button class="ghost" title="Close (Esc)" onclick={onclose}><Icon name="close" /></button>
  </header>
  <div class="split">
    <ul class="commits">
      {#if !commits}
        <li class="note faint">Loading…</li>
      {:else if commits.length === 0}
        <li class="note faint">This file has no history (not committed yet?).</li>
      {/if}
      {#each commits ?? [] as c (c.sha + c.path)}
        <li>
          <button class="ghost commit" class:active={current?.sha === c.sha} onclick={() => (current = c)} ondblclick={() => onreveal(c.sha)} title="Double-click to show it in the graph">
            <span class="avatar" style:background={personColor(c.email)}>{initials(c.author)}</span>
            <span class="text min0">
              <span class="subject ellipsis">{c.subject}</span>
              <span class="meta faint ellipsis">
                <span class="mono">{c.short}</span> · {c.author} · {shortDate(c.time)}
                {#if c.oldPath}· <span class="ren">{STATUS_LABEL.R.toLowerCase()} from {c.oldPath}</span>{/if}
              </span>
            </span>
          </button>
        </li>
      {/each}
    </ul>
    <div class="diff">
      {#if current}
        {#key current.sha}
          <DiffView
            {repoPath}
            embedded
            target={{ kind: "commit", sha: current.sha, file: { path: current.path, oldPath: current.oldPath, status: current.status } }}
            reloadKey={0}
            onclose={onclose}
            onchanged={() => {}}
            onblame={(p, sha) => onblame(p, sha)}
          />
        {/key}
      {/if}
    </div>
  </div>
</section>

<style>
  .history { height: 100%; display: flex; flex-direction: column; min-width: 0; }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
    background: linear-gradient(180deg, var(--bg), var(--bg-2));
    flex: none;
  }
  .title { flex: 1; }
  .min0 { min-width: 0; }
  .path { font-weight: 650; }
  .sub { font-size: 11.5px; }
  .tool { display: inline-flex; align-items: center; gap: 5px; font-size: 12px; padding: 4px 8px; }
  .split { flex: 1; display: grid; grid-template-columns: minmax(240px, 34%) 1fr; min-height: 0; }
  .commits { list-style: none; margin: 0; padding: 6px; overflow-y: auto; border-right: 1px solid var(--border); background: var(--bg-2); }
  .commit { display: flex; align-items: center; gap: 9px; width: 100%; text-align: left; padding: 7px 8px; border-radius: 8px; }
  .commit.active { background: var(--bg-sel); box-shadow: inset 3px 0 0 var(--accent); }
  .avatar {
    width: 24px; height: 24px; border-radius: 50%; color: #fff; font-size: 9.5px; font-weight: 700; flex: none;
    display: inline-flex; align-items: center; justify-content: center;
    box-shadow: 0 1px 3px rgba(var(--shadow-rgb), 0.25);
  }
  .text { display: flex; flex-direction: column; gap: 1px; }
  .subject { font-size: 12.5px; font-weight: 550; }
  .meta { font-size: 11px; }
  .ren { color: var(--accent-ink); }
  .note { padding: 14px; font-size: 12.5px; }
  .diff { min-width: 0; min-height: 0; }
</style>
