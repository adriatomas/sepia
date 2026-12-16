<script lang="ts">
  import Icon from "./Icon.svelte";
  import type { Branch, PullRequest, PullsState, RefTarget, Refs } from "./types";

  let {
    refs,
    onreveal,
    oncheckout,
    onmenu,
    pulls = null,
    activePr = null,
    onpr,
    onprmenu,
    onprcreate,
    onprconnect,
    onprrefresh,
  }: {
    refs: Refs | null;
    onreveal: (sha: string) => void;
    oncheckout: (ref: string) => void;
    onmenu: (target: RefTarget, x: number, y: number) => void;
    /** null: the repo has no GitHub / GitLab remote */
    pulls?: PullsState | null;
    activePr?: number | null;
    onpr?: (pr: PullRequest) => void;
    onprmenu?: (pr: PullRequest, x: number, y: number) => void;
    onprcreate?: () => void;
    onprconnect?: () => void;
    onprrefresh?: () => void;
  } = $props();

  function menu(e: MouseEvent, target: RefTarget) {
    e.preventDefault();
    onmenu(target, e.clientX, e.clientY);
  }

  let filter = $state("");
  let open = $state<Record<string, boolean>>({ local: true, remote: true, prs: true, tags: false, stashes: false });

  const match = (name: string) => !filter || name.toLowerCase().includes(filter.toLowerCase());

  const local = $derived((refs?.local ?? []).filter((b) => match(b.name)));
  const tags = $derived((refs?.tags ?? []).filter((t) => match(t.name)));
  const stashes = $derived((refs?.stashes ?? []).filter((s) => match(s.message)));
  const prs = $derived((pulls?.items ?? []).filter((p) => match(`#${p.number} ${p.title} ${p.headBranch} ${p.author}`)));
  const prWord = $derived(pulls?.forge.kind === "gitlab" ? "Merge requests" : "Pull requests");
  const forgeName = $derived(pulls?.forge.kind === "gitlab" ? "GitLab" : "GitHub");
  const remotes = $derived.by(() => {
    const groups = new Map<string, Branch[]>();
    for (const b of refs?.remote ?? []) {
      if (!match(b.name)) continue;
      const [remote] = b.name.split("/", 1);
      if (!groups.has(remote)) groups.set(remote, []);
      groups.get(remote)!.push(b);
    }
    return [...groups.entries()];
  });

  function toggle(key: string) {
    open[key] = !open[key];
  }
</script>

<aside class="left">
  <div class="filter">
    <Icon name="search" size={12} />
    <input placeholder="Filter" bind:value={filter} />
  </div>

  <div class="sections">
    <button class="section ghost" onclick={() => toggle("local")}>
      <span class="chev" class:open={open.local}><Icon name="chevron" size={10} /></span>
      <Icon name="branch" size={13} /> Local <span class="count">{refs?.local.length ?? 0}</span>
    </button>
    {#if open.local}
      {#each local as b (b.full)}
        <button
          class="item ghost"
          class:current={b.isHead}
          title={b.upstream ? `${b.name} → ${b.upstream}` : b.name}
          onclick={() => onreveal(b.sha)}
          ondblclick={() => !b.isHead && oncheckout(b.name)}
          oncontextmenu={(e) => menu(e, { kind: "local", name: b.name, sha: b.sha, isHead: b.isHead })}
        >
          <span class="mark">{#if b.isHead}<Icon name="check" size={12} />{/if}</span>
          <span class="name ellipsis">{b.name}</span>
          {#if b.gone}<span class="badge faint">gone</span>{/if}
          {#if b.behind}<span class="badge">{b.behind}<Icon name="down" size={10} /></span>{/if}
          {#if b.ahead}<span class="badge">{b.ahead}<Icon name="up" size={10} /></span>{/if}
        </button>
      {/each}
    {/if}

    <button class="section ghost" onclick={() => toggle("remote")}>
      <span class="chev" class:open={open.remote}><Icon name="chevron" size={10} /></span>
      <Icon name="cloud" size={13} /> Remote <span class="count">{refs?.remote.length ?? 0}</span>
    </button>
    {#if open.remote}
      {#each remotes as [remote, branches] (remote)}
        <div class="group faint">{remote}</div>
        {#each branches as b (b.full)}
          <button
            class="item ghost nested"
            title="Double-click to check out"
            onclick={() => onreveal(b.sha)}
            ondblclick={() => oncheckout(b.name)}
            oncontextmenu={(e) => menu(e, { kind: "remote", name: b.name, sha: b.sha })}
          >
            <span class="name ellipsis">{b.name.slice(remote.length + 1)}</span>
          </button>
        {/each}
      {/each}
    {/if}

    {#if pulls}
      <div class="section-row">
        <button class="section ghost" onclick={() => toggle("prs")}>
          <span class="chev" class:open={open.prs}><Icon name="chevron" size={10} /></span>
          <Icon name="pr" size={13} /> {prWord}
          <span class="count">{pulls.status === "ready" ? pulls.items.length : "·"}</span>
        </button>
        <button class="ghost mini" title="Create {pulls.forge.kind === "gitlab" ? "merge request" : "pull request"}" aria-label="Create" onclick={() => onprcreate?.()}><Icon name="plus" size={12} /></button>
        <button class="ghost mini" class:spin={pulls.status === "loading"} title="Refresh" aria-label="Refresh" onclick={() => onprrefresh?.()}><Icon name="refresh" size={12} /></button>
      </div>
      {#if open.prs}
        {#if pulls.status === "loading" && !pulls.items.length}
          <div class="note faint">Loading…</div>
        {:else if pulls.status === "auth"}
          <div class="note">
            <span class="faint">Connect your {forgeName} account to view and create {prWord.toLowerCase()}.</span>
            <button class="link" onclick={() => onprconnect?.()}><Icon name="key" size={11} /> Connect…</button>
          </div>
        {:else if pulls.status === "error"}
          <div class="note">
            <span class="err">{pulls.error}</span>
            <button class="link" onclick={() => onprrefresh?.()}>Retry</button>
          </div>
        {:else if !prs.length}
          <div class="note faint">{filter ? "No matches" : `No open ${prWord.toLowerCase()}`}</div>
        {:else}
          {#each prs as pr (pr.number)}
            <button
              class="item ghost pr"
              class:current={activePr === pr.number}
              title="#{pr.number} · {pr.author} · {pr.headBranch} → {pr.baseBranch}{pr.fromFork ? ' (fork)' : ''}"
              onclick={() => onpr?.(pr)}
              oncontextmenu={(e) => { e.preventDefault(); onprmenu?.(pr, e.clientX, e.clientY); }}
            >
              <span class="num">#{pr.number}</span>
              <span class="name ellipsis">{pr.title}</span>
              {#if pr.draft}<span class="chip">draft</span>{/if}
            </button>
          {/each}
        {/if}
      {/if}
    {/if}

    <button class="section ghost" onclick={() => toggle("tags")}>
      <span class="chev" class:open={open.tags}><Icon name="chevron" size={10} /></span>
      <Icon name="tag" size={13} /> Tags <span class="count">{refs?.tags.length ?? 0}</span>
    </button>
    {#if open.tags}
      {#each tags as t (t.name)}
        <button class="item ghost" onclick={() => onreveal(t.sha)} ondblclick={() => oncheckout(t.name)} oncontextmenu={(e) => menu(e, { kind: "tag", name: t.name, sha: t.sha })}>
          <span class="name ellipsis">{t.name}</span>
        </button>
      {/each}
    {/if}

    <button class="section ghost" onclick={() => toggle("stashes")}>
      <span class="chev" class:open={open.stashes}><Icon name="chevron" size={10} /></span>
      <Icon name="stash" size={13} /> Stashes <span class="count">{refs?.stashes.length ?? 0}</span>
    </button>
    {#if open.stashes}
      {#each stashes as s (s.sha)}
        <button class="item ghost stash" title="{s.selector} · click to apply, pop or delete" onclick={(e) => menu(e, { kind: "stash", selector: s.selector, message: s.message })} oncontextmenu={(e) => menu(e, { kind: "stash", selector: s.selector, message: s.message })}>
          <span class="name ellipsis">{s.message}</span>
        </button>
      {/each}
    {/if}
  </div>
</aside>

<style>
  .left {
    height: 100%;
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, var(--bg), var(--bg-2));
    min-width: 0;
  }
  .filter {
    display: flex;
    align-items: center;
    gap: 6px;
    padding: 10px 10px 9px;
    color: var(--text-3);
    border-bottom: 1px solid var(--border);
    box-shadow: 0 2px 6px rgba(var(--shadow-rgb), 0.04);
  }
  .filter input { flex: 1; min-width: 0; padding: 5px 8px; font-size: 12px; border-radius: 14px; }
  .sections { overflow-y: auto; flex: 1; padding: 6px 6px 14px; }
  .section {
    display: flex;
    align-items: center;
    gap: 7px;
    width: 100%;
    border-radius: 7px;
    padding: 7px 8px;
    margin-top: 4px;
    font-size: 10.5px;
    font-weight: 700;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-2);
    text-align: left;
    white-space: nowrap;
  }
  .chev { display: inline-flex; transition: transform 0.2s var(--ease); color: var(--text-3); }
  .chev.open { transform: rotate(90deg); }
  .count {
    margin-left: auto;
    font-weight: 600;
    color: var(--text-3);
    background: var(--bg-3);
    border-radius: 9px;
    padding: 0 7px;
    box-shadow: var(--shadow-inset);
    letter-spacing: 0;
  }
  .section-row { display: flex; align-items: center; gap: 1px; margin-top: 4px; }
  .section-row .section { margin-top: 0; flex: 1; min-width: 0; }
  .mini { padding: 4px 5px; border-radius: 6px; color: var(--text-3); display: inline-flex; }
  .mini:hover { color: var(--text); }
  .mini.spin :global(svg) { animation: spin 0.9s linear infinite; }
  @keyframes spin { to { transform: rotate(360deg); } }
  .note { padding: 4px 10px 6px 26px; font-size: 12px; display: flex; flex-direction: column; align-items: flex-start; gap: 4px; line-height: 1.35; }
  .note .err { color: var(--del); }
  .link { padding: 2px 0; border: none; background: none; box-shadow: none; color: var(--accent-ink); font-size: 12px; font-weight: 600; display: inline-flex; align-items: center; gap: 4px; cursor: pointer; }
  .link:hover { text-decoration: underline; transform: none; }
  .item.pr { padding-left: 24px; gap: 6px; }
  .num { font-family: var(--mono); font-size: 11px; color: var(--text-3); flex: none; }
  .chip { font-size: 10px; padding: 0 6px; border-radius: 8px; background: var(--bg-3); color: var(--text-2); flex: none; }
  .group { padding: 6px 10px 2px 26px; font-size: 11px; font-weight: 600; letter-spacing: 0.02em; }
  .item {
    display: flex;
    align-items: center;
    gap: 5px;
    width: 100%;
    border-radius: 7px;
    padding: 4px 8px 4px 10px;
    text-align: left;
    font-size: 12.5px;
    transition: background-color 0.12s, transform 0.12s var(--ease), box-shadow 0.12s;
    animation: item-in 0.22s var(--ease) both;
  }
  @keyframes item-in { from { opacity: 0; transform: translateX(-6px); } }
  .item:hover { transform: translateX(2px); }
  .item.nested { padding-left: 30px; }
  .item.stash { color: var(--text-2); padding-left: 26px; }
  .item.current {
    font-weight: 700;
    color: var(--accent-ink);
    background: linear-gradient(90deg, color-mix(in srgb, var(--accent) 14%, transparent), color-mix(in srgb, var(--accent) 4%, transparent));
    box-shadow: inset 0 0 0 1px color-mix(in srgb, var(--accent) 16%, transparent);
  }
  .mark { width: 14px; display: inline-flex; color: var(--accent); flex: none; }
  .name { flex: 1; min-width: 0; }
  .badge {
    display: inline-flex;
    align-items: center;
    gap: 1px;
    font-size: 11px;
    color: var(--text-2);
    flex: none;
  }
</style>
