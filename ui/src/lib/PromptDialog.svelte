<script lang="ts">
  // Generic "fill in a few fields and confirm" dialog (also used, with no fields, to
  // confirm destructive actions).
  import { onMount } from "svelte";
  import Modal from "./Modal.svelte";
  import type { PromptSpec } from "./types";

  let { spec, onclose }: { spec: PromptSpec; onclose: () => void } = $props();

  // one dialog instance per spec (the parent re-keys it), so reading it once is intended
  // svelte-ignore state_referenced_locally
  let values = $state<Record<string, string>>(Object.fromEntries(spec.fields.map((f) => [f.key, f.value ?? ""])));
  let busy = $state(false);
  let form: HTMLFormElement | undefined = $state();

  const valid = $derived(spec.fields.every((f) => !f.required || (values[f.key] ?? "").trim().length > 0));

  async function submit() {
    if (!valid || busy) return;
    busy = true;
    try {
      const keepOpen = await spec.onsubmit(values);
      if (keepOpen !== true) onclose();
    } finally {
      busy = false;
    }
  }

  onMount(() => {
    const first = form?.querySelector<HTMLInputElement | HTMLTextAreaElement>("input, textarea");
    if (first) {
      first.focus();
      first.select?.();
    } else form?.querySelector<HTMLButtonElement>("button[type=submit]")?.focus();
  });
</script>

<Modal title={spec.title} width={460} closable={!busy} {onclose}>
  <form bind:this={form} onsubmit={(e) => { e.preventDefault(); submit(); }}>
    {#if spec.text}<p class="text">{spec.text}</p>{/if}
    {#each spec.fields as f (f.key)}
      <label>
        <span>{f.label}</span>
        {#if f.multiline}
          <textarea rows="4" bind:value={values[f.key]} placeholder={f.placeholder ?? ""} disabled={busy}></textarea>
        {:else}
          <input bind:value={values[f.key]} placeholder={f.placeholder ?? ""} disabled={busy} spellcheck="false" autocomplete="off" />
        {/if}
      </label>
    {/each}
    <div class="actions">
      <button type="button" onclick={onclose} disabled={busy}>Cancel</button>
      <button type="submit" class={spec.danger ? "danger" : "primary"} disabled={!valid || busy}>{busy ? "Working…" : spec.confirm}</button>
    </div>
  </form>
</Modal>

<style>
  form { display: flex; flex-direction: column; gap: 12px; }
  .text { margin: 0; color: var(--text-2); line-height: 1.5; white-space: pre-line; }
  label { display: flex; flex-direction: column; gap: 5px; }
  label span { font-size: 11.5px; font-weight: 600; color: var(--text-2); }
  textarea { resize: vertical; }
  .actions { display: flex; justify-content: flex-end; gap: 8px; margin-top: 4px; }
  .danger { background: var(--del); border-color: var(--del); color: #fff; font-weight: 600; }
  .danger:hover:not(:disabled) { filter: brightness(1.06); background: var(--del); }
</style>
