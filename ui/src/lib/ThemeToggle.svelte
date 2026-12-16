<script lang="ts">
  // Explicit theme menu: System / Light / Dark. A plain cycling button looked
  // broken whenever "system" resolved to the theme already on screen.
  import { scale } from "svelte/transition";
  import { cubicOut } from "svelte/easing";
  import Icon from "./Icon.svelte";
  import { dur } from "./motion";
  import { setThemePref, theme, type ThemePref } from "./theme.svelte";

  let { placement = "below" }: { placement?: "below" | "below-left" } = $props();

  let open = $state(false);
  let root: HTMLDivElement | undefined = $state();

  const OPTIONS: { pref: ThemePref; label: string; icon: string }[] = [
    { pref: "system", label: "System", icon: "auto" },
    { pref: "light", label: "Light", icon: "sun" },
    { pref: "dark", label: "Dark", icon: "moon" },
  ];

  const current = $derived(theme.resolved === "dark" ? "moon" : "sun");
  const title = $derived(
    `Theme: ${OPTIONS.find((o) => o.pref === theme.pref)?.label.toLowerCase()}${theme.pref === "system" ? ` (currently ${theme.resolved === "dark" ? "dark" : "light"})` : ""}`,
  );

  function choose(pref: ThemePref) {
    setThemePref(pref);
    open = false;
  }

  function onWindowPointer(e: PointerEvent) {
    if (open && root && !root.contains(e.target as Node)) open = false;
  }
</script>

<svelte:window onpointerdown={onWindowPointer} onkeydown={(e) => open && e.key === "Escape" && (open = false)} />

<div class="theme" bind:this={root}>
  <button class="ghost toggle" class:active={open} {title} aria-label={title} aria-haspopup="menu" aria-expanded={open} onclick={() => (open = !open)}>
    {#key current}
      <span class="spin-in"><Icon name={current} size={15} /></span>
    {/key}
    {#if theme.pref === "system"}<span class="auto-dot" title="Follows system"></span>{/if}
  </button>

  {#if open}
    <div class="menu {placement}" role="menu" transition:scale={{ start: 0.92, duration: dur(140), easing: cubicOut }}>
      {#each OPTIONS as o (o.pref)}
        <button class="ghost item" class:on={theme.pref === o.pref} role="menuitemradio" aria-checked={theme.pref === o.pref} onclick={() => choose(o.pref)}>
          <Icon name={o.icon} size={14} />
          <span>{o.label}</span>
          {#if theme.pref === o.pref}<span class="check"><Icon name="check" size={12} /></span>{/if}
        </button>
      {/each}
    </div>
  {/if}
</div>

<style>
  .theme { position: relative; }
  .toggle { position: relative; display: inline-flex; align-items: center; justify-content: center; width: 30px; height: 28px; padding: 0; border-radius: 8px; }
  .toggle.active { background: var(--bg-hover); }
  .spin-in { display: inline-flex; animation: spin-in 0.35s var(--ease); }
  @keyframes spin-in { from { transform: rotate(-90deg) scale(0.6); opacity: 0; } }
  .auto-dot {
    position: absolute; right: 5px; bottom: 5px; width: 5px; height: 5px; border-radius: 50%;
    background: var(--accent); box-shadow: 0 0 0 1.5px var(--bg);
  }
  .menu {
    position: absolute;
    top: calc(100% + 6px);
    right: 0;
    z-index: 50;
    min-width: 160px;
    padding: 5px;
    border-radius: 10px;
    background: linear-gradient(180deg, var(--card-top), var(--card-bottom));
    border: 1px solid var(--border);
    box-shadow: var(--shadow-3);
    transform-origin: top right;
  }
  .item {
    display: flex; align-items: center; gap: 9px; width: 100%;
    padding: 6px 9px; border-radius: 7px; text-align: left; font-size: 12.5px;
  }
  .item.on { color: var(--accent-ink); font-weight: 600; }
  .check { margin-left: auto; display: inline-flex; color: var(--accent); }
</style>
