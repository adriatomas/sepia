<script lang="ts">
  // Interactive rebase editor. Rows are shown newest first (like the graph); the plan
  // sent to git is oldest first. squash/fixup melt a commit into the one below it.
  import { call } from "./api";
  import { initials, personColor, shortDate } from "./format";
  import Icon from "./Icon.svelte";
  import { toastError } from "./toast.svelte";
  import type { RebaseAction, RebaseCommit } from "./types";

  let {
    repoPath,
    base,
    baseShort,
    branch,
    onclose,
    onstart,
  }: {
    repoPath: string;
    base: string;
    baseShort: string;
    branch: string;
    onclose: () => void;
    /** run the rebase (the parent handles busy state, conflicts and refresh) */
    onstart: (steps: { sha: string; action: RebaseAction; message?: string }[]) => Promise<boolean>;
  } = $props();

  type Row = RebaseCommit & { action: RebaseAction; newMessage: string };
  let rows = $state<Row[]>([]); // newest first
  let loading = $state(true);
  let current = $state(0);
  let dragFrom = $state<number | null>(null);
  let dragOver = $state<number | null>(null);
  let running = $state(false);

  const ACTIONS: { key: RebaseAction; label: string; hint: string }[] = [
    { key: "pick", label: "Pick", hint: "Keep the commit (p)" },
    { key: "reword", label: "Reword", hint: "Keep the commit and edit its message (r)" },
    { key: "squash", label: "Squash", hint: "Combine with the commit below, keeping both messages (s)" },
    { key: "fixup", label: "Fixup", hint: "Combine with the commit below, discarding this message (f)" },
    { key: "drop", label: "Drop", hint: "Remove the commit (d)" },
  ];

  $effect(() => {
    const b = base;
    let cancelled = false;
    loading = true;
    call<RebaseCommit[]>("repo.rebaseTodo", { repo: repoPath, base: b })
      .then((list) => {
        if (cancelled) return;
        rows = list.reverse().map((c) => ({ ...c, action: "pick", newMessage: c.message }));
        originalOrder = rows.map((r) => r.sha);
        current = 0;
      })
      .catch((e) => { if (!cancelled) { toastError(e); onclose(); } })
      .finally(() => !cancelled && (loading = false));
    return () => { cancelled = true; };
  });

  // the oldest kept commit (bottom-most not dropped) has nothing below to melt into
  const oldestKept = $derived([...rows].reverse().find((r) => r.action !== "drop"));
  const invalid = $derived(oldestKept && (oldestKept.action === "squash" || oldestKept.action === "fixup"));
  const changedPlan = $derived(rows.some((r, i) => r.action !== "pick" || i !== rowsOriginalIndex(r)));
  // (a reword whose text was not changed is just a pick; the parent sends no message)
  const pushedCount = $derived(rows.filter((r) => r.pushed).length);
  let originalOrder: string[] = []; // set once on load (not reactive on purpose)
  function rowsOriginalIndex(r: Row) {
    return originalOrder.indexOf(r.sha);
  }

  function setAction(i: number, a: RebaseAction) {
    rows[i].action = a;
    current = i;
  }

  function move(from: number, to: number) {
    if (to < 0 || to >= rows.length || from === to) return;
    const [r] = rows.splice(from, 1);
    rows.splice(to, 0, r);
    current = to;
  }

  function onKey(e: KeyboardEvent) {
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA")) {
      if (e.key === "Escape") (t as HTMLElement).blur();
      return;
    }
    if (e.key === "Escape") { onclose(); return; }
    if (!rows.length) return;
    const k = e.key.toLowerCase();
    const map: Record<string, RebaseAction> = { p: "pick", r: "reword", s: "squash", f: "fixup", d: "drop" };
    if (!e.metaKey && !e.ctrlKey && map[k]) { e.preventDefault(); setAction(current, map[k]); return; }
    if (e.key === "ArrowUp" || e.key === "ArrowDown") {
      e.preventDefault();
      const to = current + (e.key === "ArrowUp" ? -1 : 1);
      if (e.altKey) move(current, to);
      else if (to >= 0 && to < rows.length) current = to;
    }
  }

  async function start() {
    if (invalid || running) return;
    running = true;
    const steps = [...rows].reverse().map((r) => ({
      sha: r.sha,
      action: r.action,
      message: (r.action === "reword" || r.action === "squash") && r.newMessage.trim() !== r.message.trim() ? r.newMessage : undefined,
    }));
    try {
      const ok = await onstart(steps);
      if (ok) onclose();
    } finally {
      running = false;
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<section class="irb">
  <header>
    <Icon name="commit" />
    <div class="title min0">
      <div class="path ellipsis">Interactive rebase of <strong>{branch}</strong> onto <span class="mono">{baseShort}</span></div>
      <div class="sub faint">Drag to reorder (or ⌥↑ ⌥↓) · keys p r s f d · newest on top</div>
    </div>
    <button class="ghost" title="Cancel (Esc)" onclick={onclose}><Icon name="close" /></button>
  </header>

  {#if pushedCount}
    <div class="warn">
      <Icon name="up" size={13} /> {pushedCount} {pushedCount === 1 ? "commit is" : "commits are"} already on the remote: you will need to force push afterwards.
    </div>
  {/if}

  <div class="list" role="listbox" aria-label="Rebase commits">
    {#if loading}
      <div class="note faint">Loading commits…</div>
    {:else if rows.length === 0}
      <div class="note faint">No commits between {baseShort} and HEAD.</div>
    {/if}
    {#each rows as r, i (r.sha)}
      {@const melted = r.action === "squash" || r.action === "fixup"}
      <div
        class="row {r.action}"
        class:current={i === current}
        class:over={dragOver === i && dragFrom !== i}
        role="option"
        aria-selected={i === current}
        tabindex="-1"
        draggable="true"
        ondragstart={(e) => { dragFrom = i; e.dataTransfer?.setData("text/plain", r.sha); }}
        ondragover={(e) => { e.preventDefault(); dragOver = i; }}
        ondragleave={() => dragOver === i && (dragOver = null)}
        ondrop={(e) => { e.preventDefault(); if (dragFrom !== null) move(dragFrom, i); dragFrom = null; dragOver = null; }}
        ondragend={() => { dragFrom = null; dragOver = null; }}
        onclick={() => (current = i)}
        onkeydown={() => {}}
      >
        <span class="grip" title="Drag to reorder">⋮⋮</span>
        <div class="actions" role="radiogroup">
          {#each ACTIONS as a (a.key)}
            <button class="act {a.key}" class:on={r.action === a.key} title={a.hint} role="radio" aria-checked={r.action === a.key}
              onclick={(e) => { e.stopPropagation(); setAction(i, a.key); }}>{a.label}</button>
          {/each}
        </div>
        <div class="commit min0" class:melted>
          {#if melted}<span class="melt" title="Combined into the commit below">↳</span>{/if}
          <span class="avatar" style:background={personColor(r.email)}>{initials(r.author)}</span>
          <div class="min0 grow">
            {#if r.action === "reword" || r.action === "squash"}
              <textarea class="msg" rows={Math.min(5, Math.max(1, r.newMessage.split("\n").length))} bind:value={r.newMessage}
                placeholder={r.action === "squash" ? "Message for the combined commit (empty = join both messages)" : "New message"}
                onclick={(e) => e.stopPropagation()}></textarea>
            {:else}
              <div class="subject ellipsis">{r.subject}</div>
            {/if}
            <div class="meta faint"><span class="mono">{r.short}</span> · {r.author} · {shortDate(r.time)}{#if r.pushed} · <span class="pushed">on the remote</span>{/if}</div>
          </div>
        </div>
      </div>
    {/each}
    {#if rows.length}
      <div class="base faint"><span class="mono">{baseShort}</span> — base (unchanged)</div>
    {/if}
  </div>

  <footer>
    {#if invalid}
      <span class="error">The oldest commit can't be Squash or Fixup: there is nothing below it to combine with.</span>
    {:else}
      <span class="faint">{rows.filter((r) => r.action === "drop").length} dropped · {rows.filter((r) => r.action === "squash" || r.action === "fixup").length} squashed · {rows.filter((r) => r.action === "reword").length} reworded</span>
    {/if}
    <span class="grow"></span>
    <button onclick={onclose} disabled={running}>Cancel</button>
    <button class="primary" onclick={start} disabled={running || loading || !rows.length || invalid || !changedPlan}>
      {running ? "Rewriting…" : "Start rebase"}
    </button>
  </footer>
</section>

<style>
  .irb { height: 100%; display: flex; flex-direction: column; min-width: 0; }
  header {
    display: flex; align-items: center; gap: 10px; padding: 10px 14px;
    border-bottom: 1px solid var(--border); background: linear-gradient(180deg, var(--bg), var(--bg-2)); flex: none;
  }
  .title { flex: 1; }
  .min0 { min-width: 0; }
  .grow { flex: 1; }
  .sub { font-size: 11.5px; }
  .warn {
    margin: 10px 14px 0; padding: 8px 12px; border-radius: 8px; font-size: 12px;
    background: color-mix(in srgb, var(--warn) 14%, transparent); color: var(--text);
    display: flex; align-items: center; gap: 8px;
  }
  .list { flex: 1; overflow: auto; padding: 10px 14px; display: flex; flex-direction: column; gap: 6px; }
  .row {
    display: flex; align-items: center; gap: 12px; padding: 8px 10px; border-radius: 10px;
    background: var(--bg); border: 1px solid var(--border); box-shadow: var(--shadow-1);
    transition: background-color 0.15s, box-shadow 0.15s, opacity 0.15s, transform 0.15s var(--ease);
    outline: none;
  }
  .row.current { box-shadow: var(--ring), var(--shadow-1); border-color: var(--accent); }
  .row.over { transform: translateY(3px); box-shadow: 0 -3px 0 var(--accent), var(--shadow-1); }
  .row.drop { opacity: 0.5; }
  .row.drop .subject { text-decoration: line-through; }
  .row.squash, .row.fixup { margin-left: 26px; background: var(--bg-2); }
  .grip { color: var(--text-3); cursor: grab; letter-spacing: -2px; font-size: 13px; user-select: none; }
  .actions { display: inline-flex; background: var(--bg-3); border-radius: 8px; padding: 2px; box-shadow: var(--shadow-inset); flex: none; }
  .act { border: none; box-shadow: none; background: transparent; padding: 3px 8px; font-size: 11px; border-radius: 6px; color: var(--text-2); }
  .act:hover:not(:disabled) { transform: none; box-shadow: none; background: var(--bg-hover); }
  .act.on { color: #fff; font-weight: 650; }
  .act.on.pick { background: var(--accent); }
  .act.on.reword { background: #8b5cf6; }
  .act.on.squash, .act.on.fixup { background: var(--warn); }
  .act.on.drop { background: var(--del); }
  .commit { display: flex; align-items: center; gap: 9px; flex: 1; }
  .melt { color: var(--warn); font-weight: 700; }
  .avatar {
    width: 22px; height: 22px; border-radius: 50%; color: #fff; font-size: 9px; font-weight: 700; flex: none;
    display: inline-flex; align-items: center; justify-content: center;
  }
  .subject { font-size: 13px; font-weight: 550; }
  .meta { font-size: 11px; margin-top: 1px; }
  .pushed { color: var(--warn); }
  .msg { width: 100%; font-size: 12.5px; resize: vertical; padding: 4px 7px; }
  .base { padding: 6px 12px; font-size: 11.5px; border-left: 2px dashed var(--border-strong); margin-left: 16px; }
  .note { padding: 16px; }
  footer {
    display: flex; align-items: center; gap: 10px; padding: 10px 14px; border-top: 1px solid var(--border);
    background: var(--bg-2); font-size: 12px; flex: none;
  }
  .error { color: var(--del); font-weight: 600; }
</style>
