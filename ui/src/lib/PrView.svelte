<script lang="ts">
  // One pull / merge request: state, size, checks, reviews and description,
  // with checkout and "open in the browser". No remote avatars (no network beyond the API).
  import Icon from "./Icon.svelte";
  import { call, copyText, openExternal, RpcError } from "./api";
  import { initials, longDate, personColor, shortDate } from "./format";
  import { toast } from "./toast.svelte";
  import type { ForgeInfo, PullDetail, PullRequest } from "./types";

  let {
    repoPath,
    forge,
    number,
    summary = null,
    localBranch = null,
    busy = false,
    onclose,
    oncheckout,
    onreveal,
  }: {
    repoPath: string;
    forge: ForgeInfo;
    number: number;
    /** list entry, shown while the detail loads */
    summary?: PullRequest | null;
    /** the local branch already checked out for this PR, if any */
    localBranch?: string | null;
    busy?: boolean;
    onclose: () => void;
    oncheckout: (pr: PullRequest) => void;
    onreveal: (sha: string) => void;
  } = $props();

  let detail = $state<PullDetail | null>(null);
  let error = $state<string | null>(null);

  const pr = $derived<PullRequest | null>(detail ?? summary);
  const word = $derived(forge.kind === "gitlab" ? "merge request" : "pull request");
  const site = $derived(forge.kind === "gitlab" ? "GitLab" : "GitHub");

  async function load() {
    error = null;
    try {
      detail = await call<PullDetail>("forge.pr", { repo: repoPath, number });
    } catch (e) {
      error = e instanceof RpcError ? e.message : String(e);
    }
  }

  $effect(() => {
    number;
    detail = null;
    load();
  });

  const STATE: Record<string, { label: string; cls: string }> = {
    open: { label: "Open", cls: "open" },
    merged: { label: "Merged", cls: "merged" },
    closed: { label: "Closed", cls: "closed" },
  };
  const REVIEW: Record<string, { label: string; icon: string; cls: string }> = {
    approved: { label: "approved", icon: "check", cls: "ok" },
    changes_requested: { label: "requested changes", icon: "edit", cls: "bad" },
    commented: { label: "commented", icon: "commit", cls: "" },
  };
  const CHECKS: Record<string, string> = {
    success: "All checks passed",
    failure: "Some checks failed",
    pending: "Checks in progress",
    none: "No checks",
  };

  async function copyLink() {
    if (pr && (await copyText(pr.url))) toast("success", "Link copied");
  }
</script>

<div class="prv">
  <header>
    <Icon name="pr" />
    <div class="title min0">
      <div class="headline ellipsis selectable">
        {#if pr}<span class="num">#{pr.number}</span> {pr.title}{:else}#{number}{/if}
      </div>
      {#if pr}
        <div class="sub faint ellipsis">
          <span class="state {pr.draft && pr.state === 'open' ? 'draft' : STATE[pr.state].cls}">{pr.draft && pr.state === "open" ? "Draft" : STATE[pr.state].label}</span>
          {pr.author} wants to merge
          <code>{pr.headBranch}</code>{#if pr.fromFork} <span class="fork">(fork)</span>{/if} → <code>{pr.baseBranch}</code>
          · updated {shortDate(pr.updated)}
        </div>
      {/if}
    </div>
    <button class="ghost" title="Close (Esc)" aria-label="Close" onclick={onclose}><Icon name="close" /></button>
  </header>

  <div class="body">
    {#if pr}
      <div class="actions">
        {#if localBranch}
          <span class="here"><Icon name="check" size={12} /> On your branch <code>{localBranch}</code></span>
        {:else}
          <button class="primary" disabled={busy} onclick={() => oncheckout(pr!)}
            title={pr.fromFork ? `Fetch the PR into the local branch pr/${pr.number}` : `Create or switch to the branch ${pr.headBranch}`}>
            <Icon name="branch" /> Checkout
          </button>
        {/if}
        <button onclick={() => openExternal(pr!.url)}><Icon name="external" /> Open in {site}</button>
        <button class="ghost" onclick={copyLink}><Icon name="copy" /> Copy link</button>
        {#if pr.headSha}
          <button class="ghost" onclick={() => onreveal(pr!.headSha)} title="If the commit is already in your repo"><Icon name="commit" /> Show in graph</button>
        {/if}
      </div>
    {/if}

    {#if error}
      <div class="error">Couldn't load the details: {error} <button class="ghost" onclick={load}>Retry</button></div>
    {:else if !detail}
      <div class="faint loading">Loading details…</div>
    {:else}
      <div class="facts">
        {#if detail.checks && detail.checks.state !== "none"}
          <div class="fact checks {detail.checks.state}">
            <span class="dot"></span>
            <div>
              <strong>{CHECKS[detail.checks.state]}</strong>
              <div class="faint small">{detail.checks.success} passed · {detail.checks.failure} failed · {detail.checks.pending} in progress</div>
            </div>
          </div>
        {/if}
        <div class="fact">
          <Icon name="file" />
          <div>
            <strong>
              {#if detail.additions !== null}<span class="add">+{detail.additions}</span> <span class="del">−{detail.deletions}</span>{/if}
              {#if detail.changedFiles !== null} · {detail.changedFiles} {detail.changedFiles === "1" ? "file" : "files"}{/if}
            </strong>
            <div class="faint small">
              {#if detail.commits !== null}{detail.commits} {detail.commits === 1 ? "commit" : "commits"} · {/if}{detail.comments ?? 0} {(detail.comments ?? 0) === 1 ? "comment" : "comments"}
              {#if detail.mergeable === false} · <span class="del">has conflicts with {pr?.baseBranch}</span>{/if}
            </div>
          </div>
        </div>
      </div>

      {#if detail.reviews.length}
        <div class="reviews">
          {#each detail.reviews as r (r.author)}
            <span class="review {REVIEW[r.state].cls}">
              <span class="avatar" style:background={personColor(r.author)}>{initials(r.author)}</span>
              {r.author} <span class="faint">{REVIEW[r.state].label}</span>
            </span>
          {/each}
        </div>
      {/if}

      {#if detail.labels.length}
        <div class="labels">{#each detail.labels as l (l)}<span class="label">{l}</span>{/each}</div>
      {/if}

      <div class="desc selectable" class:empty={!detail.body.trim()}>
        {detail.body.trim() || "No description."}
      </div>
      <div class="faint small foot">Opened {longDate(detail.created)} · {forge.path}</div>
    {/if}
  </div>
</div>

<style>
  .prv { height: 100%; display: flex; flex-direction: column; min-width: 0; }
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
  .headline { font-weight: 650; font-size: 14px; }
  .num { color: var(--text-3); font-weight: 600; }
  .sub { font-size: 11.5px; margin-top: 2px; }
  .sub code, .here code { font-family: var(--mono); font-size: 11px; background: var(--bg-3); padding: 0 5px; border-radius: 5px; color: var(--text-2); }
  .fork { color: var(--warn); }
  .state { display: inline-block; font-size: 10.5px; font-weight: 700; padding: 1px 8px; border-radius: 9px; margin-right: 4px; color: #fff; }
  .state.open { background: #3f9a5c; }
  .state.draft { background: var(--text-3); }
  .state.merged { background: #8257c9; }
  .state.closed { background: #c0473e; }
  .body { flex: 1; overflow-y: auto; padding: 14px 16px 20px; display: flex; flex-direction: column; gap: 14px; }
  .actions { display: flex; flex-wrap: wrap; gap: 8px; align-items: center; }
  .actions button { display: inline-flex; align-items: center; gap: 6px; font-size: 12.5px; }
  .here { display: inline-flex; align-items: center; gap: 6px; font-size: 12.5px; color: var(--accent-ink); font-weight: 600; padding-right: 4px; }
  .facts { display: grid; grid-template-columns: repeat(auto-fit, minmax(220px, 1fr)); gap: 10px; }
  .fact {
    display: flex; align-items: flex-start; gap: 10px; padding: 10px 12px; border-radius: 10px;
    background: var(--bg-2); border: 1px solid var(--border); font-size: 12.5px;
  }
  .small { font-size: 11.5px; margin-top: 2px; }
  .dot { width: 10px; height: 10px; border-radius: 50%; margin-top: 3px; flex: none; background: var(--text-3); }
  .checks.success .dot { background: #3f9a5c; box-shadow: 0 0 0 3px color-mix(in srgb, #3f9a5c 22%, transparent); }
  .checks.failure .dot { background: #c0473e; box-shadow: 0 0 0 3px color-mix(in srgb, #c0473e 22%, transparent); }
  .checks.pending .dot { background: var(--warn); animation: pulse 1.4s ease-in-out infinite; }
  @keyframes pulse { 50% { opacity: 0.35; } }
  .add { color: var(--add); }
  .del { color: var(--del); }
  .reviews { display: flex; flex-wrap: wrap; gap: 8px; }
  .review { display: inline-flex; align-items: center; gap: 6px; font-size: 12px; padding: 3px 10px 3px 4px; border-radius: 14px; background: var(--bg-2); border: 1px solid var(--border); }
  .review.ok { border-color: color-mix(in srgb, #3f9a5c 45%, var(--border)); }
  .review.bad { border-color: color-mix(in srgb, #c0473e 45%, var(--border)); }
  .avatar { width: 20px; height: 20px; border-radius: 50%; color: #fff; font-size: 8.5px; font-weight: 700; display: inline-flex; align-items: center; justify-content: center; }
  .labels { display: flex; flex-wrap: wrap; gap: 6px; }
  .label { font-size: 11px; padding: 1px 9px; border-radius: 9px; background: var(--bg-sel); color: var(--accent-ink); font-weight: 600; }
  .desc {
    white-space: pre-wrap; word-break: break-word; font-size: 13px; line-height: 1.55; padding: 12px 14px;
    border-radius: 10px; background: var(--bg); border: 1px solid var(--border); box-shadow: var(--shadow-inset);
  }
  .desc.empty { color: var(--text-3); font-style: italic; }
  .foot { margin-top: -6px; }
  .loading { font-size: 12.5px; }
  .error { color: var(--del); font-size: 12.5px; display: flex; align-items: center; gap: 8px; }
</style>
