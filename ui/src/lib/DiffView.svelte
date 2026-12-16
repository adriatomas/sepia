<script lang="ts">
  import { call } from "./api";
  import Icon from "./Icon.svelte";
  import { STATUS_LABEL } from "./format";
  import { toastError } from "./toast.svelte";
  import type { DiffTarget, FileDiff } from "./types";

  let {
    repoPath,
    target,
    reloadKey,
    onclose,
    onchanged,
    onhistory,
    onblame,
    embedded = false,
  }: {
    repoPath: string;
    target: DiffTarget;
    reloadKey: number;
    onclose: () => void;
    onchanged: () => void;
    onhistory?: (path: string) => void;
    onblame?: (path: string, sha?: string) => void;
    /** inside another view (file history): no close button, no Esc handling */
    embedded?: boolean;
  } = $props();

  // ---- partial staging: one hunk, or some lines of it
  const partialOk = $derived(target.kind !== "commit" && !target.file.oldPath && target.file.status !== "U");
  let sel = $state<{ hunk: number; lines: number[] } | null>(null);
  let anchor: { hunk: number; line: number } | null = null;
  let confirmDiscard = $state<number | null>(null);
  let working = $state(false);

  function toggleLine(e: MouseEvent, hunk: number, line: number, kind: string) {
    if (!partialOk || (kind !== "add" && kind !== "del")) return;
    e.preventDefault();
    const h = diff?.hunks[hunk];
    if (!h) return;
    if (e.shiftKey && anchor && anchor.hunk === hunk && sel?.hunk === hunk) {
      const [a, b] = [Math.min(anchor.line, line), Math.max(anchor.line, line)];
      const range = h.lines.map((l, i) => i).filter((i) => i >= a && i <= b && (h.lines[i].kind === "add" || h.lines[i].kind === "del"));
      sel = { hunk, lines: [...new Set([...sel.lines, ...range])] };
    } else {
      const cur = sel?.hunk === hunk ? sel.lines : [];
      const next = cur.includes(line) ? cur.filter((i) => i !== line) : [...cur, line];
      sel = next.length ? { hunk, lines: next } : null;
      anchor = { hunk, line };
    }
    confirmDiscard = null;
  }

  async function applyPart(hunk: number, action: "stage" | "unstage" | "discard") {
    if (action === "discard" && confirmDiscard !== hunk) {
      confirmDiscard = hunk;
      return;
    }
    working = true;
    try {
      const lines = sel?.hunk === hunk ? sel.lines : undefined;
      await call("repo.patchLines", { repo: repoPath, path: target.file.path, action, hunk, lines });
      sel = null;
      confirmDiscard = null;
      onchanged();
    } catch (e) {
      toastError(e);
    } finally {
      working = false;
    }
  }

  const partLabel = (hunk: number, verb: string) => {
    const n = sel?.hunk === hunk ? sel.lines.length : 0;
    return n ? `${verb} ${n} ${n === 1 ? "line" : "lines"}` : `${verb} hunk`;
  };

  let diff = $state<FileDiff | null>(null);
  let loading = $state(true);

  $effect(() => {
    const t = target;
    void reloadKey;
    let cancelled = false;
    loading = true;
    sel = null;
    confirmDiscard = null;
    call<FileDiff>("repo.diff", {
      repo: repoPath,
      path: t.file.path,
      oldPath: t.file.oldPath,
      kind: t.kind,
      sha: t.sha,
      status: t.file.status,
    })
      .then((d) => { if (!cancelled) diff = d; })
      .catch((e) => { if (!cancelled) { diff = null; toastError(e); } })
      .finally(() => { if (!cancelled) loading = false; });
    return () => { cancelled = true; };
  });

  async function toggleStage() {
    const paths = target.file.oldPath ? [target.file.path, target.file.oldPath] : [target.file.path];
    try {
      await call(target.kind === "staged" ? "repo.unstage" : "repo.stage", { repo: repoPath, paths });
      onchanged();
      onclose();
    } catch (e) {
      toastError(e);
    }
  }

  const kindLabel = $derived(
    target.kind === "commit" ? `commit ${target.sha?.slice(0, 7)}` : target.kind === "staged" ? "staged" : "unstaged",
  );
</script>

<svelte:window onkeydown={(e) => !embedded && e.key === "Escape" && onclose()} />

<section class="diff">
  <header>
    <span class="status-letter status-{target.file.status}">{target.file.status === "?" ? "+" : target.file.status}</span>
    <div class="title min0">
      <div class="path ellipsis selectable">{target.file.path}</div>
      <div class="sub faint ellipsis">
        {STATUS_LABEL[target.file.status] ?? target.file.status} · {kindLabel}
        {#if target.file.oldPath} · from {target.file.oldPath}{/if}
      </div>
    </div>
    {#if diff}
      <span class="stat"><span class="add">+{diff.additions}</span> <span class="del">−{diff.deletions}</span></span>
    {/if}
    {#if onhistory && target.file.status !== "?"}
      <button class="ghost tool" title="File history" onclick={() => onhistory(target.file.path)}><Icon name="commit" /> History</button>
    {/if}
    {#if onblame && target.file.status !== "?" && target.file.status !== "D"}
      <button class="ghost tool" title="Who changed each line" onclick={() => onblame(target.file.path, target.kind === "commit" ? target.sha : undefined)}><Icon name="search" /> Blame</button>
    {/if}
    {#if target.kind !== "commit" && target.file.status !== "U"}
      <button onclick={toggleStage}>{target.kind === "staged" ? "Unstage file" : "Stage file"}</button>
    {/if}
    {#if !embedded}<button class="ghost" title="Close (Esc)" onclick={onclose}><Icon name="close" /></button>{/if}
  </header>

  <div class="body">
    {#if loading && !diff}
      <div class="note faint">Loading diff…</div>
    {:else if diff?.binary}
      <div class="note faint">Binary file: content not shown.</div>
    {:else if diff && diff.hunks.length === 0}
      <div class="note faint">No content changes (probably a mode change or a pure rename).</div>
    {:else if diff}
      <table class="mono selectable">
        <tbody>
          {#each diff.hunks as h, hi (hi)}
            <tr class="hunk">
              <td class="ln"></td><td class="ln"></td>
              <td class="code">
                <div class="hunk-row">
                  <span class="ellipsis">{h.header}</span>
                  {#if partialOk}
                    <span class="hunk-actions">
                      {#if target.kind === "unstaged"}
                        <button class="mini" disabled={working} onclick={() => applyPart(hi, "stage")}>{partLabel(hi, "Stage")}</button>
                        {#if target.file.status !== "?"}
                          <button class="mini" class:danger={confirmDiscard === hi} disabled={working} onclick={() => applyPart(hi, "discard")}>
                            {confirmDiscard === hi ? "Confirm discard" : partLabel(hi, "Discard")}
                          </button>
                        {/if}
                      {:else}
                        <button class="mini" disabled={working} onclick={() => applyPart(hi, "unstage")}>{partLabel(hi, "Unstage")}</button>
                      {/if}
                    </span>
                  {/if}
                </div>
              </td>
            </tr>
            {#each h.lines as l, li (li)}
              <tr class={l.kind} class:picked={sel?.hunk === hi && sel.lines.includes(li)}>
                <td class="ln" class:pick={partialOk && (l.kind === "add" || l.kind === "del")} title={partialOk && (l.kind === "add" || l.kind === "del") ? "Click to select the line (⇧-click for a range)" : ""}
                  onmousedown={(e) => toggleLine(e, hi, li, l.kind)}>{l.old ?? ""}</td>
                <td class="ln" class:pick={partialOk && (l.kind === "add" || l.kind === "del")} onmousedown={(e) => toggleLine(e, hi, li, l.kind)}>{l.new ?? ""}</td>
                <td class="code"><span class="sign">{l.kind === "add" ? "+" : l.kind === "del" ? "−" : " "}</span>{l.text}</td>
              </tr>
            {/each}
          {/each}
        </tbody>
      </table>
      {#if diff.truncated}
        <div class="note warn">Diff truncated: too large to show in full.</div>
      {/if}
    {/if}
  </div>
</section>

<style>
  .diff { height: 100%; display: flex; flex-direction: column; min-width: 0; }
  header {
    display: flex;
    align-items: center;
    gap: 10px;
    padding: 10px 14px;
    border-bottom: 1px solid var(--border);
    background: linear-gradient(180deg, var(--bg), var(--bg-2));
    box-shadow: 0 3px 10px rgba(var(--shadow-rgb), 0.06);
    position: relative;
    z-index: 1;
    flex: none;
  }
  .title { flex: 1; }
  .tool { display: inline-flex; align-items: center; gap: 5px; font-size: 12px; padding: 4px 8px; }
  .hunk-row { display: flex; align-items: center; gap: 10px; min-width: 0; }
  .hunk-row .ellipsis { flex: 1; min-width: 0; }
  .hunk-actions { display: inline-flex; gap: 6px; flex: none; font-family: -apple-system, BlinkMacSystemFont, sans-serif; }
  .mini { font-size: 11px; padding: 1px 9px; border-radius: 6px; }
  .mini.danger { background: var(--del); border-color: var(--del); color: #fff; }
  .ln.pick { cursor: pointer; }
  .ln.pick:hover { background: color-mix(in srgb, var(--accent) 22%, var(--bg-2)); color: var(--text); }
  tr.picked td { box-shadow: inset 0 0 0 9999px color-mix(in srgb, var(--accent) 16%, transparent); }
  tr.picked .ln { color: var(--accent-ink); font-weight: 700; }
  .min0 { min-width: 0; }
  .path { font-weight: 650; }
  .sub { font-size: 11.5px; }
  .stat {
    font-family: var(--mono);
    font-size: 12px;
    white-space: nowrap;
    padding: 2px 8px;
    border-radius: 7px;
    background: var(--bg-3);
    box-shadow: var(--shadow-inset);
  }
  .add { color: var(--add); font-weight: 600; }
  .del { color: var(--del); font-weight: 600; }
  .body { flex: 1; overflow: auto; }
  table { border-collapse: collapse; width: 100%; font-size: 12px; line-height: 19px; }
  td { padding: 0 8px; vertical-align: top; }
  .ln {
    width: 1%;
    min-width: 44px;
    text-align: right;
    color: var(--text-3);
    background: var(--bg-2);
    user-select: none;
    -webkit-user-select: none;
    border-right: 1px solid var(--border);
    font-size: 11px;
  }
  .code { white-space: pre; tab-size: 4; }
  .sign { display: inline-block; width: 14px; color: var(--text-3); user-select: none; -webkit-user-select: none; }
  tbody tr { transition: background-color 0.1s; }
  tr.add { background: var(--add-bg); }
  tr.add .ln { background: var(--add-ln-bg); color: var(--add-ln-ink); }
  tr.add .sign { color: var(--add); }
  tr.del { background: var(--del-bg); }
  tr.del .ln { background: var(--del-ln-bg); color: var(--del-ln-ink); }
  tr.del .sign { color: var(--del); }
  tr.ctx:hover, tr.add:hover, tr.del:hover { filter: brightness(0.98); }
  tr.meta .code { color: var(--text-3); font-style: italic; }
  tr.hunk td {
    background: linear-gradient(180deg, var(--hunk-top), var(--hunk-bottom));
    color: var(--accent-ink);
    padding-top: 4px;
    padding-bottom: 4px;
    border-top: 1px solid color-mix(in srgb, var(--accent) 15%, transparent);
    border-bottom: 1px solid color-mix(in srgb, var(--accent) 15%, transparent);
  }
  .note { padding: 16px; }
  .note.warn { color: var(--warn); }
</style>
