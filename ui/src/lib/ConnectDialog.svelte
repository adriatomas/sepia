<script lang="ts">
  // Connect a GitHub / GitLab account: the GitHub CLI session if it exists, or a
  // personal token checked against the API and kept in the macOS Keychain.
  import Modal from "./Modal.svelte";
  import Icon from "./Icon.svelte";
  import { call, openExternal, RpcError } from "./api";
  import type { ForgeInfo } from "./types";

  let {
    repoPath,
    forge,
    onconnected,
    onclose,
  }: {
    repoPath: string;
    forge: ForgeInfo;
    onconnected: (how: string) => void;
    onclose: () => void;
  } = $props();

  let token = $state("");
  let busy = $state(false);
  let error = $state<string | null>(null);

  const github = $derived(forge.kind === "github");
  const site = $derived(github ? "GitHub" : "GitLab");
  const tokenUrl = $derived(
    github
      ? forge.host === "github.com"
        ? "https://github.com/settings/tokens/new?scopes=repo&description=GitOcean"
        : `https://${forge.host}/settings/tokens/new?scopes=repo&description=GitOcean`
      : `https://${forge.host}/-/user_settings/personal_access_tokens?name=GitOcean&scopes=api`,
  );

  async function save() {
    if (!token.trim() || busy) return;
    busy = true;
    error = null;
    try {
      const r = await call<{ login: string }>("forge.connect", { repo: repoPath, token });
      token = "";
      onconnected(`Connected to ${site} as ${r.login}`);
    } catch (e) {
      error = e instanceof RpcError && e.code === "auth_required" ? `${site} rejected that token.` : e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }

  async function retryCli() {
    busy = true;
    error = null;
    try {
      const info = await call<ForgeInfo | null>("forge.info", { repo: repoPath, refresh: true });
      if (info?.auth) onconnected("Using your GitHub CLI session");
      else error = "gh is still not signed in to " + forge.host + ". Run “gh auth login” in the terminal.";
    } finally {
      busy = false;
    }
  }

  async function disconnect() {
    busy = true;
    try {
      await call("forge.disconnect", { repo: repoPath });
      onconnected(`${site} token removed`);
    } finally {
      busy = false;
    }
  }
</script>

<Modal title="Connect to {site}" width={520} closable={!busy} {onclose}>
  <div class="wrap">
    <p class="lead">
      To view and create {github ? "pull requests" : "merge requests"} for <strong>{forge.path}</strong>,
      GitOcean talks to the <strong>{forge.host}</strong> API, and nothing else.
    </p>

    {#if github}
      <div class="option">
        <div class="opt-title"><Icon name="terminal" /> GitHub CLI</div>
        <p class="faint">If you use <code>gh</code>, GitOcean reuses its session without storing anything. Sign in with <code>gh auth login</code>, then click Retry with gh.</p>
        <button onclick={retryCli} disabled={busy}><Icon name="refresh" /> Retry with gh</button>
      </div>
    {/if}

    <form class="option" onsubmit={(e) => { e.preventDefault(); save(); }}>
      <div class="opt-title"><Icon name="key" /> Personal access token</div>
      <p class="faint">
        Create one with the <code>{github ? "repo" : "api"}</code> scope and paste it here. It is verified with {site} and stored in the macOS Keychain.
      </p>
      <div class="row">
        <!-- svelte-ignore a11y_autofocus -->
        <input type="password" bind:value={token} placeholder={github ? "ghp_… or github_pat_…" : "glpat-…"} autocomplete="off" spellcheck="false" disabled={busy} autofocus={!github} />
        <button type="submit" class="primary" disabled={busy || !token.trim()}>{busy ? "Verifying…" : "Save"}</button>
      </div>
      <button type="button" class="link" onclick={() => openExternal(tokenUrl)}><Icon name="external" size={12} /> Create a token on {site}</button>
    </form>

    {#if error}<div class="error">{error}</div>{/if}

    <div class="actions">
      {#if forge.auth === "saved"}
        <button class="ghost danger" onclick={disconnect} disabled={busy}><Icon name="trash" /> Remove saved token</button>
      {/if}
      <span class="grow"></span>
      <button onclick={onclose} disabled={busy}>Close</button>
    </div>
  </div>
</Modal>

<style>
  .wrap { display: flex; flex-direction: column; gap: 12px; }
  .lead { margin: 0; font-size: 12.5px; line-height: 1.5; }
  .option { display: flex; flex-direction: column; gap: 7px; padding: 12px; border-radius: 10px; background: var(--bg-2); border: 1px solid var(--border); }
  .opt-title { display: flex; align-items: center; gap: 7px; font-weight: 650; font-size: 13px; }
  .option p { margin: 0; font-size: 12px; line-height: 1.5; }
  .option > button { align-self: flex-start; display: inline-flex; align-items: center; gap: 6px; }
  code { font-family: var(--mono); font-size: 11px; background: var(--bg-3); padding: 0 5px; border-radius: 5px; }
  .row { display: flex; gap: 8px; }
  .row input { flex: 1; min-width: 0; font-family: var(--mono); }
  .link { align-self: flex-start; padding: 0; border: none; background: none; box-shadow: none; color: var(--accent-ink); font-size: 12px; font-weight: 600; display: inline-flex; align-items: center; gap: 4px; }
  .link:hover { text-decoration: underline; transform: none; }
  .error { font-size: 12.5px; color: var(--del); }
  .actions { display: flex; align-items: center; gap: 8px; }
  .grow { flex: 1; }
  .danger { color: var(--del); display: inline-flex; align-items: center; gap: 6px; }
</style>
