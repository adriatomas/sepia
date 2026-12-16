<script lang="ts">
  // Resolve one conflicted file chunk by chunk: ours / theirs / both / hand-edited.
  import { call } from "./api";
  import Icon from "./Icon.svelte";
  import { toast, toastError } from "./toast.svelte";
  import type { ConflictFile } from "./types";

  let {
    repoPath,
    path,
    operation,
    onclose,
    ondone,
  }: {
    repoPath: string;
    path: string;
    /** merge / rebase / cherry-pick / revert: tells which side is "ours" */
    operation?: string;
    onclose: () => void;
    ondone: () => void;
  } = $props();

  type Choice = "ours" | "theirs" | "ours-theirs" | "theirs-ours" | "custom";
  let file = $state<ConflictFile | null>(null);
  let choices = $state<Record<number, Choice>>({});
  let custom = $state<Record<number, string>>({});
  let saving = $state(false);
  let expanded = $state<Record<number, boolean>>({});

  $effect(() => {
    const p = path;
    let cancelled = false;
    call<ConflictFile>("repo.conflictFile", { repo: repoPath, path: p })
      .then((f) => { if (!cancelled) { file = f; choices = {}; custom = {}; } })
      .catch((e) => { if (!cancelled) { toastError(e); onclose(); } });
    return () => { cancelled = true; };
  });

  const conflictIdx = $derived(file ? file.chunks.map((c, i) => (c.kind === "conflict" ? i : -1)).filter((i) => i >= 0) : []);
  const resolved = $derived(conflictIdx.filter((i) => choices[i]).length);
  // in a rebase "ours" is the branch being rebased onto and "theirs" your own commit
  const rebasing = $derived(operation === "rebase");
  // re-applying your stashed changes after a pull: "ours" is what was pulled
  const stashing = $derived(!operation && file?.theirsLabel === "Stashed changes");
  const oursName = $derived(rebasing ? "Target branch" : stashing ? "Pulled version" : "Yours");
  const theirsName = $derived(rebasing ? "Your commit" : stashing ? "Your changes" : "Incoming");

  function linesFor(i: number): string[] {
    const c = file?.chunks[i];
    if (!c || c.kind !== "conflict") return [];
    switch (choices[i]) {
      case "ours": return c.ours;
      case "theirs": return c.theirs;
      case "ours-theirs": return [...c.ours, ...c.theirs];
      case "theirs-ours": return [...c.theirs, ...c.ours];
      case "custom": return (custom[i] ?? "").split("\n");
      default: return [];
    }
  }

  function choose(i: number, ch: Choice) {
    choices[i] = ch;
    if (ch === "custom" && custom[i] === undefined) {
      const c = file?.chunks[i];
      if (c?.kind === "conflict") custom[i] = [...c.ours, ...c.theirs].join("\n");
    }
  }

  function result(): string {
    if (!file) return "";
    const out: string[] = [];
    file.chunks.forEach((c, i) => {
      if (c.kind === "common") out.push(...c.lines);
      else out.push(...linesFor(i));
    });
    let text = out.join("\n");
    if (file.trailingNewline && out.length) text += "\n";
    return text;
  }

  async function save() {
    if (!file || saving) return;
    saving = true;
    try {
      await call("repo.resolveFile", { repo: repoPath, path, content: result() });
      toast("success", `${path} resolved and staged`);
      ondone();
    } catch (e) {
      toastError(e);
    } finally {
      saving = false;
    }
  }

  async function keepSide(side: "ours" | "theirs") {
    saving = true;
    try {
      await call("repo.resolveSide", { repo: repoPath, path, side });
      toast("success", `${path}: ${side === "ours" ? oursName.toLowerCase() : theirsName.toLowerCase()} (whole file)`);
      ondone();
    } catch (e) {
      toastError(e);
    } finally {
      saving = false;
    }
  }

  const PREVIEW = 3;
</script>

<svelte:window onkeydown={(e) => {
  const t = e.target as HTMLElement | null;
  if (e.key === "Escape" && !(t && t.tagName === "TEXTAREA")) onclose();
}} />

<section class="ce">
  <header>
    <span class="status-letter status-U">U</span>
    <div class="title min0">
      <div class="path ellipsis selectable">{path}</div>
      <div class="sub faint">
        {#if file && !file.binary}{resolved} of {conflictIdx.length} {conflictIdx.length === 1 ? "conflict resolved" : "conflicts resolved"}{:else}Conflict{/if}
        {#if file?.oursLabel} · {oursName}: <span class="mono">{file.oursLabel}</span>{/if}
        {#if file?.theirsLabel} · {theirsName}: <span class="mono">{file.theirsLabel}</span>{/if}
      </div>
    </div>
    <button disabled={saving || !file} onclick={() => keepSide("ours")} title={file && !file.hasOurs ? "The file is deleted in this version" : ""}>
      {file && !file.hasOurs ? `Delete (as in ${oursName.toLowerCase()})` : `All: ${oursName.toLowerCase()}`}
    </button>
    <button disabled={saving || !file} onclick={() => keepSide("theirs")}>
      {file && !file.hasTheirs ? `Delete (as in ${theirsName.toLowerCase()})` : `All: ${theirsName.toLowerCase()}`}
    </button>
    <button class="primary" disabled={saving || !file || file.binary || resolved < conflictIdx.length} onclick={save}>
      {saving ? "Saving…" : "Save and mark resolved"}
    </button>
    <button class="ghost" title="Close (Esc)" onclick={onclose}><Icon name="close" /></button>
  </header>

  <div class="body">
    {#if !file}
      <div class="note faint">Loading conflict…</div>
    {:else if file.binary}
      <div class="note">Binary or unreadable file: choose which version to keep with the buttons above.</div>
    {:else}
      {#each file.chunks as c, i (i)}
        {#if c.kind === "common"}
          {@const long = c.lines.length > PREVIEW * 2 + 1 && !expanded[i]}
          <pre class="common mono">{#if long}{c.lines.slice(0, i === 0 ? 0 : PREVIEW).join("\n")}{#if i !== 0}{"\n"}{/if}<button class="ghost fold" onclick={() => (expanded[i] = true)}>⋯ {c.lines.length - (i === 0 ? 0 : PREVIEW) - (i === file.chunks.length - 1 ? 0 : PREVIEW)} unchanged lines</button>{#if i !== file.chunks.length - 1}{"\n"}{c.lines.slice(-PREVIEW).join("\n")}{/if}{:else}{c.lines.join("\n")}{/if}</pre>
        {:else}
          <div class="conflict" class:done={!!choices[i]}>
            {#if !choices[i] || choices[i] === "custom"}
              <div class="sides">
                <div class="side ours">
                  <div class="side-head">{oursName}</div>
                  <pre class="mono">{c.ours.join("\n") || "(empty)"}</pre>
                </div>
                <div class="side theirs">
                  <div class="side-head">{theirsName}</div>
                  <pre class="mono">{c.theirs.join("\n") || "(empty)"}</pre>
                </div>
              </div>
            {/if}
            {#if choices[i] === "custom"}
              <textarea class="mono edit" rows={Math.min(14, Math.max(3, (custom[i] ?? "").split("\n").length + 1))} bind:value={custom[i]}></textarea>
            {:else if choices[i]}
              <div class="result-head">Result</div>
              <pre class="mono result">{linesFor(i).join("\n") || "(empty: these lines are removed)"}</pre>
            {/if}
            <div class="choices">
              <button class:on={choices[i] === "ours"} onclick={() => choose(i, "ours")}>Use {oursName.toLowerCase()}</button>
              <button class:on={choices[i] === "theirs"} onclick={() => choose(i, "theirs")}>Use {theirsName.toLowerCase()}</button>
              <button class:on={choices[i] === "ours-theirs"} onclick={() => choose(i, "ours-theirs")}>Both ({oursName.toLowerCase()} first)</button>
              <button class:on={choices[i] === "theirs-ours"} onclick={() => choose(i, "theirs-ours")}>Both ({theirsName.toLowerCase()} first)</button>
              <button class:on={choices[i] === "custom"} onclick={() => choose(i, "custom")}><Icon name="edit" size={12} /> Edit manually</button>
            </div>
          </div>
        {/if}
      {/each}
    {/if}
  </div>
</section>

<style>
  .ce { height: 100%; display: flex; flex-direction: column; min-width: 0; }
  header {
    display: flex; align-items: center; gap: 8px; padding: 10px 14px; border-bottom: 1px solid var(--border);
    background: linear-gradient(180deg, var(--bg), var(--bg-2)); flex: none;
  }
  header button { font-size: 12px; white-space: nowrap; }
  .title { flex: 1; }
  .min0 { min-width: 0; }
  .path { font-weight: 650; }
  .sub { font-size: 11.5px; }
  .body { flex: 1; overflow: auto; padding: 12px 14px 24px; display: flex; flex-direction: column; gap: 10px; }
  pre { margin: 0; font-size: 12px; line-height: 18px; white-space: pre-wrap; word-break: break-word; tab-size: 4; }
  .common { color: var(--text-2); padding: 4px 10px; }
  .fold { font-size: 11px; padding: 0 6px; color: var(--accent-ink); }
  .conflict {
    border: 1px solid color-mix(in srgb, var(--del) 40%, var(--border)); border-radius: 10px; overflow: hidden;
    background: var(--bg); box-shadow: var(--shadow-1);
  }
  .conflict.done { border-color: color-mix(in srgb, var(--add) 50%, var(--border)); }
  .sides { display: grid; grid-template-columns: 1fr 1fr; }
  .side { min-width: 0; }
  .side + .side { border-left: 1px solid var(--border); }
  .side-head { font-size: 10.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.06em; padding: 5px 10px; }
  .ours .side-head { color: var(--accent-ink); background: var(--bg-sel); }
  .theirs .side-head { color: #7c3aed; background: rgba(139, 92, 246, 0.12); }
  .side pre { padding: 6px 10px; }
  .result-head { font-size: 10.5px; font-weight: 700; text-transform: uppercase; letter-spacing: 0.06em; padding: 5px 10px; color: var(--add); background: var(--add-bg); }
  .result { padding: 6px 10px; background: color-mix(in srgb, var(--add) 6%, transparent); }
  .edit { width: calc(100% - 20px); margin: 8px 10px 0; font-size: 12px; }
  .choices { display: flex; flex-wrap: wrap; gap: 6px; padding: 8px 10px; border-top: 1px solid var(--border); background: var(--bg-2); }
  .choices button { font-size: 11.5px; padding: 3px 10px; display: inline-flex; align-items: center; gap: 5px; }
  .choices button.on { background: var(--accent); border-color: var(--accent); color: var(--on-accent); }
  .note { padding: 16px; }
</style>
