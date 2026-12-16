<script lang="ts">
  // New pull / merge request from a branch. Suggests base, title (single commit →
  // its subject) and the repo's PR template; pushes the branch first if needed.
  import Modal from "./Modal.svelte";
  import Icon from "./Icon.svelte";
  import { call, RpcError } from "./api";
  import type { ForgeInfo, PullDefaults, PullRequest, Refs } from "./types";

  let {
    repoPath,
    forge,
    refs,
    branch,
    oncreated,
    onauth,
    onclose,
  }: {
    repoPath: string;
    forge: ForgeInfo;
    refs: Refs | null;
    branch: string;
    oncreated: (pr: PullRequest) => void;
    /** the API wants credentials: open the connect dialog */
    onauth: () => void;
    onclose: () => void;
  } = $props();

  let head = $state("");
  let base = $state("");
  let title = $state("");
  let body = $state("");
  let draft = $state(false);
  let defaults = $state<PullDefaults | null>(null);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let titleEdited = false;
  let bodyEdited = false;

  const word = $derived(forge.kind === "gitlab" ? "merge request" : "pull request");
  const locals = $derived((refs?.local ?? []).map((b) => b.name));
  const prefix = $derived(`${forge.remote}/`);
  const bases = $derived(
    (refs?.remote ?? [])
      .map((b) => b.name)
      .filter((n) => n.startsWith(prefix) && n !== `${forge.remote}/HEAD`)
      .map((n) => n.slice(prefix.length)),
  );

  $effect.pre(() => {
    if (!head) head = branch;
  });

  // suggestions follow the chosen branch (without overwriting what the user typed)
  $effect(() => {
    const h = head;
    if (!h) return;
    call<PullDefaults>("forge.prDefaults", { repo: repoPath, branch: h })
      .then((d) => {
        if (h !== head) return;
        defaults = d;
        if (!base) base = d.base;
        if (!titleEdited) title = d.title;
        if (!bodyEdited) body = d.body;
      })
      .catch((e) => (error = e instanceof RpcError ? e.message : String(e)));
  });

  const sameBranch = $derived(!!head && head === base);
  const canCreate = $derived(!busy && !!head && !!base && !!title.trim() && !sameBranch);

  async function create() {
    if (!canCreate) return;
    busy = true;
    error = null;
    try {
      const pr = await call<PullRequest>("forge.createPr", {
        repo: repoPath,
        head,
        base,
        title: title.trim(),
        body,
        draft,
        push: defaults?.needsPush ?? true,
      });
      oncreated(pr);
    } catch (e) {
      if (e instanceof RpcError && e.code === "auth_required") onauth();
      else error = e instanceof RpcError ? e.message : String(e);
    } finally {
      busy = false;
    }
  }
</script>

<Modal title="Create {word}" width={600} closable={!busy} {onclose}>
  <form onsubmit={(e) => { e.preventDefault(); create(); }}>
    <div class="row">
      <label class="grow">
        <span>From branch</span>
        <select bind:value={head} disabled={busy}>
          {#each locals as b (b)}<option value={b}>{b}</option>{/each}
        </select>
      </label>
      <span class="arrow"><Icon name="chevron" /></span>
      <label class="grow">
        <span>Into (base on {forge.remote})</span>
        <select bind:value={base} disabled={busy}>
          {#if base && !bases.includes(base)}<option value={base}>{base}</option>{/if}
          {#each bases as b (b)}<option value={b}>{b}</option>{/each}
        </select>
      </label>
    </div>
    {#if sameBranch}<div class="warn">The branch and the base are the same.</div>{/if}
    <label>
      <span>Title</span>
      <!-- svelte-ignore a11y_autofocus -->
      <input bind:value={title} oninput={() => (titleEdited = true)} disabled={busy} autofocus spellcheck="true" />
    </label>
    <label>
      <span>Description</span>
      <textarea bind:value={body} oninput={() => (bodyEdited = true)} rows="7" disabled={busy} placeholder="What changes and why (Markdown)"></textarea>
    </label>
    <label class="check">
      <input type="checkbox" bind:checked={draft} disabled={busy} />
      Create as draft
    </label>
    {#if defaults}
      <p class="hint faint">
        {defaults.commits} {defaults.commits === 1 ? "commit" : "commits"} ahead of {forge.remote}/{defaults.base}.
        {#if defaults.needsPush}<strong>{head}</strong> will be pushed to <strong>{forge.remote}</strong> first.{:else}The branch is already pushed.{/if}
      </p>
    {/if}
    {#if error}<div class="error">{error}</div>{/if}
    <div class="actions">
      <button type="button" onclick={onclose} disabled={busy}>Cancel</button>
      <button type="submit" class="primary" disabled={!canCreate}>
        {busy ? (defaults?.needsPush ? "Pushing and creating…" : "Creating…") : defaults?.needsPush ? "Push and create" : "Create"}
      </button>
    </div>
  </form>
</Modal>

<style>
  form { display: flex; flex-direction: column; gap: 12px; }
  label { display: flex; flex-direction: column; gap: 5px; }
  label span { font-size: 11.5px; font-weight: 600; color: var(--text-2); }
  .row { display: flex; align-items: flex-end; gap: 8px; }
  .grow { flex: 1; min-width: 0; }
  .arrow { padding-bottom: 8px; color: var(--text-3); }
  select { height: 31px; }
  textarea { resize: vertical; font-family: inherit; font-size: 12.5px; line-height: 1.5; }
  .check { flex-direction: row; align-items: center; gap: 8px; font-size: 12.5px; }
  .hint { font-size: 11.5px; margin: 0; line-height: 1.5; }
  .warn { font-size: 12px; color: var(--warn); margin-top: -6px; }
  .error { font-size: 12.5px; color: var(--del); }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 2px; }
</style>
