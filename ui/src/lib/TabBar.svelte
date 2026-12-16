<script lang="ts">
  import { cubicOut } from "svelte/easing";
  import { fly } from "svelte/transition";
  import { isTauri } from "./api";
  import Icon from "./Icon.svelte";
  import { dur } from "./motion";
  import type { TabInfo } from "./types";

  let {
    tabs,
    active,
    onselect,
    onclose,
    onnew,
  }: {
    tabs: TabInfo[];
    active: number;
    onselect: (id: number) => void;
    onclose: (id: number) => void;
    onnew: () => void;
  } = $props();

  function onAux(e: MouseEvent, id: number) {
    if (e.button === 1) {
      e.preventDefault();
      onclose(id); // middle click closes, like a browser
    }
  }
</script>

<nav class="tabbar" class:tauri={isTauri} data-tauri-drag-region>
  <div class="tabs" role="tablist" data-tauri-drag-region>
    {#each tabs as t, i (t.id)}
      <div
        class="tab"
        class:active={t.id === active}
        role="tab"
        tabindex="0"
        aria-selected={t.id === active}
        title={t.path ?? "New tab"}
        in:fly={{ y: 8, duration: dur(180), easing: cubicOut }}
        onclick={() => onselect(t.id)}
        onauxclick={(e) => onAux(e, t.id)}
        onkeydown={(e) => (e.key === "Enter" || e.key === " ") && onselect(t.id)}
      >
        <span class="icon">{#if t.path}<Icon name="folder" size={12} />{:else}<Icon name="plus" size={12} />{/if}</span>
        <span class="label ellipsis">{t.title}</span>
        {#if i < 9}<span class="key faint">⌘{i + 1}</span>{/if}
        <button class="close ghost" title="Close tab (⌘W)" onclick={(e) => { e.stopPropagation(); onclose(t.id); }}>
          <Icon name="close" size={10} />
        </button>
      </div>
    {/each}
    <button class="new ghost" title="New tab (⌘T)" onclick={onnew}><Icon name="plus" size={13} /></button>
  </div>
</nav>

<style>
  .tabbar {
    height: 38px;
    flex: none;
    display: flex;
    align-items: flex-end;
    padding: 0 10px;
    background: var(--app-bg);
    position: relative;
    z-index: 6;
  }
  .tabbar.tauri { padding-left: 84px; } /* room for the traffic lights */
  .tabs { display: flex; align-items: flex-end; gap: 4px; min-width: 0; flex: 1; height: 100%; overflow: hidden; }
  .tab {
    position: relative;
    display: flex;
    align-items: center;
    gap: 7px;
    height: 30px;
    min-width: 120px;
    max-width: 230px;
    flex: 0 1 auto;
    padding: 0 6px 0 11px;
    border-radius: 9px 9px 0 0;
    font-size: 12.5px;
    color: var(--text-2);
    cursor: default;
    transition: background-color 0.15s, color 0.15s, box-shadow 0.15s;
    outline: none;
  }
  .tab:hover { background: color-mix(in srgb, var(--bg) 55%, transparent); color: var(--text); }
  .tab.active {
    background: linear-gradient(180deg, var(--toolbar-top), var(--toolbar-top));
    color: var(--text);
    font-weight: 600;
    box-shadow: 0 -2px 8px rgba(var(--shadow-rgb), 0.07), inset 0 2px 0 var(--accent);
  }
  .tab:focus-visible { box-shadow: var(--ring); }
  .icon { display: inline-flex; color: var(--text-3); flex: none; }
  .tab.active .icon { color: var(--accent); }
  .label { flex: 1; min-width: 0; }
  .key { font-size: 10px; flex: none; opacity: 0; transition: opacity 0.15s; }
  .tab:hover .key { opacity: 1; }
  .close { padding: 3px; border-radius: 5px; display: inline-flex; opacity: 0; transition: opacity 0.15s; flex: none; }
  .tab:hover .close, .tab.active .close { opacity: 0.75; }
  .close:hover { opacity: 1 !important; }
  .new { padding: 5px 7px; margin-bottom: 3px; border-radius: 7px; flex: none; }
</style>
