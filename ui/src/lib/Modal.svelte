<script lang="ts">
  import type { Snippet } from "svelte";
  import { cubicOut } from "svelte/easing";
  import { fade, scale } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { dur } from "./motion";

  let {
    title,
    width = 520,
    closable = true,
    onclose,
    children,
  }: { title: string; width?: number; closable?: boolean; onclose: () => void; children: Snippet } = $props();

  function onKey(e: KeyboardEvent) {
    if (e.key === "Escape" && closable) {
      e.stopPropagation();
      onclose();
    }
  }
</script>

<svelte:window onkeydown={onKey} />

<!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
<div class="backdrop" transition:fade={{ duration: dur(150) }} onclick={() => closable && onclose()}>
  <div
    class="modal"
    role="dialog"
    tabindex="-1"
    aria-modal="true"
    aria-label={title}
    style:width="{width}px"
    transition:scale={{ start: 0.95, duration: dur(200), easing: cubicOut }}
    onclick={(e) => e.stopPropagation()}
  >
    <header>
      <h2>{title}</h2>
      {#if closable}<button class="ghost x" title="Close (Esc)" onclick={onclose}><Icon name="close" /></button>{/if}
    </header>
    <div class="body">{@render children()}</div>
  </div>
</div>

<style>
  .backdrop {
    position: fixed;
    inset: 0;
    z-index: 80;
    display: flex;
    align-items: center;
    justify-content: center;
    background: color-mix(in srgb, var(--app-bg) 55%, transparent);
    backdrop-filter: blur(6px) saturate(1.1);
    -webkit-backdrop-filter: blur(6px) saturate(1.1);
  }
  .modal {
    max-width: calc(100vw - 40px);
    max-height: calc(100vh - 60px);
    display: flex;
    flex-direction: column;
    background: linear-gradient(180deg, var(--card-top), var(--card-bottom));
    border: 1px solid var(--border);
    border-radius: 14px;
    box-shadow: var(--shadow-3);
    overflow: hidden;
  }
  header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: 14px 16px 10px 20px;
  }
  h2 { margin: 0; font-size: 15.5px; font-weight: 700; letter-spacing: -0.01em; }
  .x { padding: 4px 6px; }
  .body { padding: 2px 20px 18px; overflow: auto; }
</style>
