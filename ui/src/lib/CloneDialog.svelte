<script lang="ts">
  import { onMount } from "svelte";
  import { call, isTauri, onProgress, pickFolder } from "./api";
  import Icon from "./Icon.svelte";
  import Modal from "./Modal.svelte";
  import { toastError } from "./toast.svelte";
  import type { RepoInfo } from "./types";

  let { onclose, oncloned }: { onclose: () => void; oncloned: (info: RepoInfo) => void } = $props();

  let url = $state("");
  let parent = $state("");
  let name = $state("");
  let nameEdited = $state(false);
  let busy = $state(false);
  let progress = $state("");
  let urlInput: HTMLInputElement | undefined = $state();

  /** Same rule as the core: last path segment without ".git". */
  function nameFromUrl(u: string): string {
    const t = u.trim().replace(/\/+$/, "").replace(/\.git$/, "").replace(/\/+$/, "");
    const last = t.split(/[/:\\]/).pop() ?? "";
    return last === "." || last === ".." ? "" : last;
  }

  $effect(() => {
    if (!nameEdited) name = nameFromUrl(url);
  });

  const dest = $derived(parent && name ? `${parent.replace(/\/$/, "")}/${name}` : "");
  const canClone = $derived(!busy && url.trim().length > 0 && name.trim().length > 0 && parent.length > 0);

  onMount(() => {
    let unlisten: (() => void) | undefined;
    call<{ parent: string }>("app.cloneDefaults").then((d) => (parent ||= d.parent)).catch(() => {});
    onProgress((op, line) => {
      if (op === "clone" && line !== "done") progress = line;
    }).then((u) => (unlisten = u));
    urlInput?.focus();
    return () => unlisten?.();
  });

  async function choose() {
    const p = await pickFolder();
    if (p) parent = p;
  }

  async function clone() {
    if (!canClone) return;
    busy = true;
    progress = "Connecting…";
    try {
      const info = await call<RepoInfo>("repo.clone", { url: url.trim(), parent, name: name.trim() });
      oncloned(info);
    } catch (e) {
      toastError(e);
    } finally {
      busy = false;
      progress = "";
    }
  }
</script>

<Modal title="Clone repository" width={560} closable={!busy} {onclose}>
  <form onsubmit={(e) => { e.preventDefault(); clone(); }}>
    <label>
      <span>Repository URL</span>
      <input bind:this={urlInput} bind:value={url} placeholder="git@github.com:user/repo.git  ·  https://github.com/user/repo.git" disabled={busy} spellcheck="false" autocomplete="off" />
    </label>
    <div class="row">
      <label class="grow">
        <span>Clone into folder</span>
        <input bind:value={parent} placeholder="/Users/…/apps" disabled={busy} spellcheck="false" />
      </label>
      {#if isTauri}<button type="button" class="pick" onclick={choose} disabled={busy}><Icon name="folder" /> Choose…</button>{/if}
    </div>
    <label>
      <span>Folder name</span>
      <input bind:value={name} oninput={() => (nameEdited = true)} disabled={busy} spellcheck="false" />
    </label>
    {#if dest}<div class="dest faint">Will create <span class="mono">{dest}</span></div>{/if}

    {#if busy}
      <div class="progress">
        <div class="bar"><div class="fill"></div></div>
        <div class="line mono ellipsis">{progress || "Cloning…"}</div>
      </div>
    {:else}
      <p class="hint faint">
        Uses your git credentials: SSH keys from the agent, or the macOS Keychain for HTTPS.
        GitOcean has no accounts and stores no passwords.
      </p>
    {/if}

    <div class="actions">
      <button type="button" onclick={onclose} disabled={busy}>Cancel</button>
      <button type="submit" class="primary" disabled={!canClone}>{busy ? "Cloning…" : "Clone"}</button>
    </div>
  </form>
</Modal>

<style>
  form { display: flex; flex-direction: column; gap: 12px; }
  label { display: flex; flex-direction: column; gap: 5px; }
  label span { font-size: 11.5px; font-weight: 600; color: var(--text-2); }
  .row { display: flex; align-items: flex-end; gap: 8px; }
  .grow { flex: 1; min-width: 0; }
  .pick { display: inline-flex; align-items: center; gap: 6px; height: 31px; }
  .dest { font-size: 11.5px; margin-top: -4px; word-break: break-all; }
  .hint { font-size: 11.5px; margin: 2px 0 0; line-height: 1.5; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  .progress { display: flex; flex-direction: column; gap: 6px; }
  .bar { height: 5px; border-radius: 3px; background: var(--bg-3); overflow: hidden; box-shadow: var(--shadow-inset); }
  .fill {
    width: 35%;
    height: 100%;
    border-radius: 3px;
    background: linear-gradient(90deg, var(--accent-2), var(--accent));
    animation: indeterminate 1.2s var(--ease) infinite;
  }
  @keyframes indeterminate { from { transform: translateX(-100%); } to { transform: translateX(300%); } }
  .line { font-size: 11.5px; color: var(--text-2); }
</style>
