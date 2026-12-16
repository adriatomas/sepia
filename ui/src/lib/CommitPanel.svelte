<script lang="ts">
  import { call } from "./api";
  import { longDate, initials, personColor } from "./format";
  import FileList from "./FileList.svelte";
  import Icon from "./Icon.svelte";
  import { toast, toastError } from "./toast.svelte";
  import type { CommitDetail, DiffTarget, FileChange } from "./types";

  let {
    repoPath,
    sha,
    activeDiff,
    onopenfile,
    onreveal,
    onfilemenu,
  }: {
    repoPath: string;
    sha: string;
    activeDiff: DiffTarget | null;
    onopenfile: (t: DiffTarget) => void;
    onreveal: (sha: string) => void;
    onfilemenu?: (f: FileChange, x: number, y: number) => void;
  } = $props();

  let detail = $state<CommitDetail | null>(null);
  let error = $state<string | null>(null);

  $effect(() => {
    const target = sha;
    let cancelled = false;
    error = null;
    call<CommitDetail>("repo.commit", { repo: repoPath, sha: target })
      .then((d) => { if (!cancelled) detail = d; })
      .catch((e) => { if (!cancelled) { detail = null; error = String(e.message ?? e); toastError(e); } });
    return () => { cancelled = true; };
  });

  async function copySha() {
    if (!detail) return;
    try {
      await navigator.clipboard.writeText(detail.sha);
      toast("success", "SHA copied");
    } catch {
      toast("error", "Couldn't copy to clipboard");
    }
  }

  const open = (f: FileChange) => onopenfile({ kind: "commit", file: f, sha });
</script>

<section class="panel">
  {#if detail && detail.sha === sha}
    <header>
      <div class="sha-line">
        <span class="mono faint">commit</span>
        <button class="ghost mono sha" title="Copy SHA" onclick={copySha}>{detail.sha.slice(0, 10)} <Icon name="copy" size={11} /></button>
        {#if detail.parents.length}
          <span class="faint">parent{detail.parents.length > 1 ? "s" : ""}</span>
          {#each detail.parents as p (p)}
            <button class="ghost mono parent" onclick={() => onreveal(p)}>{p.slice(0, 7)}</button>
          {/each}
        {/if}
      </div>
      <h2 class="selectable">{detail.subject}</h2>
      {#if detail.body}<pre class="body selectable">{detail.body}</pre>{/if}
      <div class="who">
        <span class="avatar" style:background={personColor(detail.email)}>{initials(detail.author)}</span>
        <div class="min0">
          <div class="ellipsis selectable"><strong>{detail.author}</strong> <span class="faint">&lt;{detail.email}&gt;</span></div>
          <div class="faint">authored on {longDate(detail.time)}</div>
          {#if detail.committer !== detail.author || detail.commitTime !== detail.time}
            <div class="faint ellipsis">committed by {detail.committer} on {longDate(detail.commitTime)}</div>
          {/if}
        </div>
      </div>
    </header>
    <div class="files-head">
      {detail.files.length} {detail.files.length === 1 ? "file" : "files"}{detail.parents.length > 1 ? " (vs. first parent)" : ""}
    </div>
    <div class="scroll">
      <FileList
        files={detail.files}
        activePath={activeDiff?.kind === "commit" && activeDiff.sha === sha ? activeDiff.file.path : null}
        onopen={open}
        onmenu={onfilemenu}
      />
    </div>
  {:else if error}
    <div class="empty faint">{error}</div>
  {:else}
    <div class="empty faint">Loading…</div>
  {/if}
</section>

<style>
  .panel { height: 100%; display: flex; flex-direction: column; min-height: 0; }
  header {
    padding: 14px 16px 14px;
    border-bottom: 1px solid var(--border);
    background: linear-gradient(180deg, var(--bg-2), var(--bg));
    box-shadow: 0 2px 8px rgba(var(--shadow-rgb), 0.04);
  }
  .sha-line { display: flex; align-items: center; gap: 5px; flex-wrap: wrap; font-size: 12px; }
  .sha, .parent {
    padding: 1px 7px;
    font-size: 11.5px;
    display: inline-flex;
    align-items: center;
    gap: 4px;
    border-radius: 6px;
    background: var(--bg-3);
    box-shadow: var(--shadow-inset);
  }
  .parent { color: var(--accent-ink); }
  h2 { font-size: 15.5px; margin: 10px 0 6px; font-weight: 650; word-break: break-word; letter-spacing: -0.005em; }
  .body {
    margin: 0 0 10px;
    padding: 8px 10px;
    font: 12.5px/1.5 var(--mono);
    white-space: pre-wrap;
    word-break: break-word;
    color: var(--text-2);
    max-height: 180px;
    overflow: auto;
    background: var(--bg-2);
    border-radius: 8px;
    box-shadow: var(--shadow-inset);
  }
  .who { display: flex; gap: 11px; align-items: center; font-size: 12px; margin-top: 10px; }
  .avatar {
    width: 34px; height: 34px; border-radius: 50%; color: #fff; font-weight: 700; font-size: 12.5px;
    display: inline-flex; align-items: center; justify-content: center; flex: none;
    box-shadow: 0 2px 6px rgba(var(--shadow-rgb), 0.22), inset 0 1px 0 rgba(255, 255, 255, 0.35), 0 0 0 3px var(--bg);
    background-image: linear-gradient(180deg, rgba(255, 255, 255, 0.22), rgba(0, 0, 0, 0.08)) !important;
    text-shadow: 0 1px 0 rgba(0, 0, 0, 0.18);
  }
  .min0 { min-width: 0; }
  .files-head { padding: 10px 16px 4px; font-size: 10.5px; font-weight: 700; color: var(--text-3); text-transform: uppercase; letter-spacing: 0.06em; }
  .scroll { overflow-y: auto; flex: 1; }
  .empty { padding: 20px; }
</style>
