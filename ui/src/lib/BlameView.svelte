<script lang="ts">
  // Who last changed each line. Consecutive lines from the same commit share one
  // annotation; a colour bar per commit makes the blocks easy to follow.
  import { call } from "./api";
  import { initials, personColor, shortDate } from "./format";
  import Icon from "./Icon.svelte";
  import { toastError } from "./toast.svelte";
  import type { Blame } from "./types";

  let {
    repoPath,
    path,
    sha,
    onclose,
    onreveal,
    onhistory,
  }: {
    repoPath: string;
    path: string;
    sha?: string;
    onclose: () => void;
    onreveal: (sha: string) => void;
    onhistory: (path: string) => void;
  } = $props();

  const MAX_LINES = 8000;
  const UNCOMMITTED = /^0+$/;
  let blame = $state<Blame | null>(null);

  $effect(() => {
    const p = path;
    const at = sha;
    let cancelled = false;
    blame = null;
    call<Blame>("repo.blame", { repo: repoPath, path: p, sha: at })
      .then((b) => !cancelled && (blame = b))
      .catch((e) => !cancelled && toastError(e));
    return () => { cancelled = true; };
  });

  const rows = $derived(blame ? blame.lines.slice(0, MAX_LINES) : []);
</script>

<svelte:window onkeydown={(e) => e.key === "Escape" && onclose()} />

<section class="blame">
  <header>
    <Icon name="search" />
    <div class="title min0">
      <div class="path ellipsis selectable">{path}</div>
      <div class="sub faint">Blame {sha ? `at ${sha.slice(0, 7)}` : "of the working file"}{blame ? ` · ${Object.keys(blame.commits).length} ${Object.keys(blame.commits).length === 1 ? "commit" : "commits"}` : ""} · click an annotation to show its commit</div>
    </div>
    <button class="ghost tool" onclick={() => onhistory(path)}><Icon name="commit" /> History</button>
    <button class="ghost" title="Close (Esc)" onclick={onclose}><Icon name="close" /></button>
  </header>
  <div class="body">
    {#if !blame}
      <div class="note faint">Computing blame…</div>
    {:else}
      <table class="mono">
        <tbody>
          {#each rows as l, i (i)}
            {@const c = blame.commits[l.sha]}
            {@const first = i === 0 || rows[i - 1].sha !== l.sha}
            {@const pending = UNCOMMITTED.test(l.sha)}
            <tr class:first>
              <td class="bar" style:background={pending ? "var(--warn)" : personColor(c?.email ?? l.sha)}></td>
              <td class="who">
                {#if first}
                  {#if pending}
                    <span class="pending">Uncommitted</span>
                  {:else}
                    <button class="ghost ann" title="{c?.summary}&#10;{c?.author} · {l.sha.slice(0, 10)}" onclick={() => onreveal(l.sha)}>
                      <span class="avatar" style:background={personColor(c?.email ?? "")}>{initials(c?.author ?? "?")}</span>
                      <span class="ellipsis">{c?.summary}</span>
                      <span class="faint date">{c ? shortDate(c.time) : ""}</span>
                    </button>
                  {/if}
                {/if}
              </td>
              <td class="ln">{l.line}</td>
              <td class="code selectable">{l.text}</td>
            </tr>
          {/each}
        </tbody>
      </table>
      {#if blame.lines.length > MAX_LINES}
        <div class="note warn">Very long file: showing the first {MAX_LINES} lines.</div>
      {/if}
    {/if}
  </div>
</section>

<style>
  .blame { height: 100%; display: flex; flex-direction: column; min-width: 0; }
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
  .body { flex: 1; overflow: auto; }
  table { border-collapse: collapse; width: 100%; font-size: 12px; line-height: 19px; }
  tr.first td { border-top: 1px solid var(--border); }
  td { padding: 0 8px; vertical-align: top; }
  .bar { width: 3px; padding: 0; }
  .who { width: 300px; max-width: 300px; background: var(--bg-2); font-family: -apple-system, BlinkMacSystemFont, sans-serif; }
  .ann { display: flex; align-items: center; gap: 7px; width: 100%; padding: 1px 0; font-size: 11.5px; text-align: left; border-radius: 4px; min-width: 0; }
  .ann:hover { color: var(--accent-ink); }
  .avatar {
    width: 16px; height: 16px; border-radius: 50%; color: #fff; font-size: 7.5px; font-weight: 700; flex: none;
    display: inline-flex; align-items: center; justify-content: center;
  }
  .date { flex: none; font-size: 11px; margin-left: auto; }
  .pending { font-size: 11px; color: var(--warn); font-weight: 600; }
  .ln { width: 1%; min-width: 44px; text-align: right; color: var(--text-3); border-right: 1px solid var(--border); user-select: none; -webkit-user-select: none; font-size: 11px; }
  .code { white-space: pre; tab-size: 4; }
  .note { padding: 16px; }
  .note.warn { color: var(--warn); }
</style>
