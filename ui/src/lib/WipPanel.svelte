<script lang="ts">
  import { call } from "./api";
  import FileList from "./FileList.svelte";
  import Icon from "./Icon.svelte";
  import { toast, toastError } from "./toast.svelte";
  import type { DiffTarget, FileChange, Status } from "./types";

  let {
    repoPath,
    status,
    activeDiff,
    onopenfile,
    onchanged,
    onfilemenu,
    ondiscardall,
  }: {
    repoPath: string;
    status: Status | null;
    activeDiff: DiffTarget | null;
    onopenfile: (t: DiffTarget) => void;
    onchanged: () => void;
    onfilemenu?: (f: FileChange, list: "staged" | "unstaged" | "conflicted", x: number, y: number) => void;
    /** discard every local change (asks first) */
    ondiscardall?: () => void;
  } = $props();

  let summary = $state("");
  let description = $state("");
  let busy = $state(false);
  let summaryInput: HTMLInputElement | undefined = $state();

  const staged = $derived(status?.staged ?? []);
  const unstaged = $derived(status?.unstaged ?? []);
  const conflicted = $derived(status?.conflicted ?? []);
  const total = $derived(new Set([...staged, ...unstaged, ...conflicted].map((f) => f.path)).size);
  const canCommit = $derived(staged.length > 0 && summary.trim().length > 0 && !busy);

  const pathsOf = (f: FileChange) => (f.oldPath ? [f.path, f.oldPath] : [f.path]);

  async function run(method: string, params: Record<string, unknown> = {}) {
    busy = true;
    try {
      await call(method, { repo: repoPath, ...params });
      onchanged();
      return true;
    } catch (e) {
      toastError(e);
      return false;
    } finally {
      busy = false;
    }
  }

  const stage = (f: FileChange) => run("repo.stage", { paths: pathsOf(f) });
  const unstage = (f: FileChange) => run("repo.unstage", { paths: pathsOf(f) });
  export const stageAll = () => run("repo.stageAll");
  export const unstageAll = () => run("repo.unstageAll");
  export const focusMessage = () => summaryInput?.focus();

  async function commit(all = false) {
    if (!summary.trim()) {
      toast("error", "Write a commit summary");
      summaryInput?.focus();
      return;
    }
    if (all && unstaged.length && !(await run("repo.stageAll"))) return;
    if (!all && staged.length === 0) {
      toast("error", "No staged changes");
      return;
    }
    const message = description.trim() ? `${summary.trim()}\n\n${description.trim()}\n` : `${summary.trim()}\n`;
    busy = true;
    try {
      const res = await call<{ sha: string }>("repo.commitCreate", { repo: repoPath, message });
      toast("success", `Commit ${res.sha.slice(0, 7)} created`);
      summary = "";
      description = "";
      onchanged();
    } catch (e) {
      toastError(e);
    } finally {
      busy = false;
    }
  }

  function onKey(e: KeyboardEvent) {
    if (e.key === "Enter" && e.metaKey) {
      e.preventDefault();
      commit(e.shiftKey);
    }
  }

  const isActive = (kind: "staged" | "unstaged") =>
    activeDiff?.kind === kind ? activeDiff.file.path : null;
</script>

<section class="panel">
  <div class="top">
    <span class="what"><strong>{total}</strong> {total === 1 ? "file change" : "file changes"}{#if status?.branch.head}{" "}on <span class="on">{status.branch.head}</span>{/if}</span>
    <button class="ghost discard-all" disabled={!total || busy} onclick={() => ondiscardall?.()} title="Discard all changes…" aria-label="Discard all changes">
      <Icon name="trash" />
    </button>
  </div>
  {#if conflicted.length}
    <div class="head conflict">
      <span>Conflicts ({conflicted.length})</span>
    </div>
    <div class="list">
      <FileList files={conflicted} onopen={(f) => onopenfile({ kind: "unstaged", file: f })} actionLabel="Mark resolved" onaction={stage} onmenu={(f, x, y) => onfilemenu?.(f, "conflicted", x, y)} />
    </div>
  {/if}

  <div class="head">
    <span>Unstaged ({unstaged.length})</span>
    <button class="small" disabled={!unstaged.length || busy} onclick={stageAll} title="⌘⇧S">Stage all</button>
  </div>
  <div class="list grow">
    {#if unstaged.length}
      <FileList files={unstaged} activePath={isActive("unstaged")} onopen={(f) => onopenfile({ kind: "unstaged", file: f })} actionLabel="Stage" onaction={stage} onmenu={(f, x, y) => onfilemenu?.(f, "unstaged", x, y)} />
    {:else}
      <div class="empty faint">No unstaged changes</div>
    {/if}
  </div>

  <div class="head">
    <span>Staged ({staged.length})</span>
    <button class="small" disabled={!staged.length || busy} onclick={unstageAll} title="⌘⇧U">Unstage all</button>
  </div>
  <div class="list grow">
    {#if staged.length}
      <FileList files={staged} activePath={isActive("staged")} onopen={(f) => onopenfile({ kind: "staged", file: f })} actionLabel="Unstage" onaction={unstage} onmenu={(f, x, y) => onfilemenu?.(f, "staged", x, y)} />
    {:else}
      <div class="empty faint">Stage files to include them in the commit</div>
    {/if}
  </div>

  <div class="composer">
    <div class="summary-row">
      <input bind:this={summaryInput} bind:value={summary} placeholder="Commit summary" maxlength="200" onkeydown={onKey} />
      <span class="count" class:over={summary.length > 72}>{72 - summary.length}</span>
    </div>
    <textarea bind:value={description} placeholder="Description (optional)" rows="4" onkeydown={onKey}></textarea>
    <button class="primary commit" disabled={!canCommit} onclick={() => commit(false)} title="⌘⏎ · ⌘⇧⏎ stages all and commits">
      {busy ? "Working…" : staged.length ? `Commit ${staged.length} ${staged.length === 1 ? "file" : "files"}` : "Stage changes to commit"}
    </button>
  </div>
</section>

<style>
  .panel { height: 100%; display: flex; flex-direction: column; min-height: 0; }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 7px 12px 7px 14px;
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-2);
    background: linear-gradient(180deg, var(--bg), var(--bg-2));
    border-bottom: 1px solid var(--border);
    border-top: 1px solid var(--border);
    box-shadow: 0 2px 6px rgba(var(--shadow-rgb), 0.04);
    position: relative;
    flex: none;
  }
  .head:first-child { border-top: none; }
  .top {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 8px;
    padding: 6px 8px 6px 14px;
    font-size: 12px;
    color: var(--text-2);
    border-bottom: 1px solid var(--border);
  }
  .top strong { color: var(--text); }
  .top .on { font-family: var(--mono); font-size: 11px; padding: 1px 6px; border-radius: 6px; background: var(--bg-sel); color: var(--accent-ink); }
  .discard-all { padding: 4px 7px; color: var(--del); display: inline-flex; }
  .discard-all:hover:not(:disabled) { background: color-mix(in srgb, var(--del) 14%, transparent); }
  .head.conflict { color: var(--conflict-ink); background: var(--conflict-bg); }
  .small { font-size: 11px; padding: 2px 9px; text-transform: none; letter-spacing: 0; font-weight: 550; }
  .list { overflow-y: auto; min-height: 40px; }
  .list.grow { flex: 1 1 0; }
  .empty { padding: 12px 16px; font-size: 12px; font-style: italic; }
  .composer {
    padding: 12px 12px 12px;
    border-top: 1px solid var(--border);
    display: flex;
    flex-direction: column;
    gap: 8px;
    flex: none;
    background: linear-gradient(180deg, var(--bg-2), var(--bg));
    box-shadow: 0 -4px 14px rgba(var(--shadow-rgb), 0.05);
  }
  .summary-row { display: flex; align-items: center; gap: 6px; }
  .summary-row input { flex: 1; min-width: 0; font-weight: 600; }
  .count { font-size: 11px; color: var(--text-3); width: 24px; text-align: right; font-variant-numeric: tabular-nums; transition: color 0.2s; }
  .count.over { color: var(--del); animation: shake 0.3s; }
  @keyframes shake { 25% { transform: translateX(-2px); } 75% { transform: translateX(2px); } }
  textarea { resize: vertical; min-height: 60px; font-size: 12.5px; }
  .commit { padding: 8px; font-weight: 650; border-radius: 8px; }
</style>
