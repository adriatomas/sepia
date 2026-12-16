<script lang="ts">
  // Shown when a pull cannot be a plain fast-forward because the branch diverged from
  // its upstream: merge or rebase. (Local changes never block a pull: they are
  // stashed and popped around it.)
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import type { PullAction, PullIssue } from "./types";

  let {
    issue,
    ahead = 0,
    behind = 0,
    branch,
    busy,
    onaction,
    onclose,
  }: {
    issue: PullIssue;
    ahead?: number;
    behind?: number;
    branch?: string;
    busy: boolean;
    onaction: (a: PullAction) => void;
    onclose: () => void;
  } = $props();
</script>

{#if issue.kind === "diverged"}
  <Modal title="Your branch and the remote have diverged" width={540} closable={!busy} {onclose}>
    <p class="lead">
      {#if branch}<strong>{branch}</strong> has{:else}Your branch has{/if}
      <span class="num up">{ahead} {ahead === 1 ? "commit" : "commits"}</span> the remote doesn't have, and the remote has
      <span class="num down">{behind}</span> you don't. It can't just move forward: choose how to combine them.
      Your uncommitted changes are put aside and come back afterwards.
    </p>
    <div class="options">
      <button class="primary option" disabled={busy} onclick={() => onaction({ do: "pull", mode: "merge" })}>
        <Icon name="branch" />
        <span><strong>Merge</strong><small>Creates a merge commit that joins both histories. Nothing is rewritten.</small></span>
      </button>
      <button class="option" disabled={busy} onclick={() => onaction({ do: "pull", mode: "rebase" })}>
        <Icon name="commit" />
        <span><strong>Rebase</strong><small>Replays your {ahead} {ahead === 1 ? "commit" : "commits"} on top of the remote (linear history). If you already pushed them, you will need to force push.</small></span>
      </button>
    </div>
    {#if busy}<div class="busy">Working…</div>{/if}
  </Modal>
{/if}

<style>
  .lead { margin: 0 0 12px; color: var(--text-2); line-height: 1.5; }
  .options { display: flex; flex-direction: column; gap: 8px; }
  .option {
    display: flex;
    align-items: flex-start;
    gap: 11px;
    text-align: left;
    padding: 10px 12px;
    border-radius: 10px;
  }
  .option span { display: flex; flex-direction: column; gap: 2px; }
  .option small { font-size: 11.5px; opacity: 0.8; font-weight: 400; line-height: 1.4; }
  .num { font-weight: 700; padding: 0 5px; border-radius: 6px; }
  .num.up { color: var(--accent-ink); background: var(--bg-sel); }
  .num.down { color: var(--warn); background: color-mix(in srgb, var(--warn) 14%, transparent); }
  .busy { margin-top: 12px; font-size: 12px; color: var(--text-3); animation: pulse 1.2s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.45; } }
</style>
