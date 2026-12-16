<script lang="ts">
  // Right-click menu with separators, danger items and one level of submenus.
  import { cubicOut } from "svelte/easing";
  import { scale } from "svelte/transition";
  import Icon from "./Icon.svelte";
  import { dur } from "./motion";
  import type { MenuItem } from "./types";

  let { items, x, y, onclose }: { items: MenuItem[]; x: number; y: number; onclose: () => void } = $props();

  let menu: HTMLDivElement | undefined = $state();
  let openSub = $state<number | null>(null);
  let pos = $state({ left: 0, top: 0 });
  let subLeft = $state(false);

  // keep the menu inside the window
  $effect(() => {
    if (!menu) return;
    const r = menu.getBoundingClientRect();
    const left = Math.min(x, window.innerWidth - r.width - 8);
    const top = Math.min(y, window.innerHeight - r.height - 8);
    pos = { left: Math.max(8, left), top: Math.max(8, top) };
    subLeft = left + r.width + 220 > window.innerWidth;
  });

  function run(item: MenuItem) {
    if (item.disabled || item.submenu || !item.action) return;
    onclose();
    item.action();
  }

  function onWindowDown(e: PointerEvent) {
    if (menu && !menu.contains(e.target as Node)) onclose();
  }
</script>

<svelte:window onpointerdown={onWindowDown} onkeydown={(e) => e.key === "Escape" && onclose()} onblur={onclose} onresize={onclose} />

<div
  class="menu"
  bind:this={menu}
  role="menu"
  tabindex="-1"
  style:left="{pos.left}px"
  style:top="{pos.top}px"
  transition:scale={{ start: 0.96, duration: dur(110), easing: cubicOut }}
  oncontextmenu={(e) => e.preventDefault()}
>
  {#each items as item, i (i)}
    {#if item.separator}
      <div class="sep" role="separator"></div>
    {:else}
      <div class="slot" role="none" onpointerenter={() => (openSub = item.submenu ? i : null)}>
        <button
          class="item"
          class:danger={item.danger}
          class:open={openSub === i}
          role="menuitem"
          disabled={item.disabled}
          title={item.hint ?? ""}
          onclick={() => (item.submenu ? (openSub = i) : run(item))}
        >
          <span class="ic">{#if item.icon}<Icon name={item.icon} size={13} />{/if}</span>
          <span class="label">{item.label}</span>
          {#if item.submenu}<span class="chev"><Icon name="chevron" size={11} /></span>{/if}
        </button>
        {#if item.submenu && openSub === i}
          <div class="menu sub" class:left={subLeft} role="menu">
            {#each item.submenu as sub, j (j)}
              {#if sub.separator}
                <div class="sep" role="separator"></div>
              {:else}
                <button class="item" class:danger={sub.danger} role="menuitem" disabled={sub.disabled} title={sub.hint ?? ""} onclick={() => run(sub)}>
                  <span class="ic">{#if sub.icon}<Icon name={sub.icon} size={13} />{/if}</span>
                  <span class="label">{sub.label}</span>
                </button>
              {/if}
            {/each}
          </div>
        {/if}
      </div>
    {/if}
  {/each}
</div>

<style>
  .menu {
    position: fixed;
    z-index: 90;
    min-width: 230px;
    padding: 5px;
    border-radius: 10px;
    background: linear-gradient(180deg, var(--card-top), var(--card-bottom));
    border: 1px solid var(--border);
    box-shadow: var(--shadow-3);
    transform-origin: top left;
    outline: none;
  }
  .sub { position: absolute; top: -5px; left: calc(100% + 4px); min-width: 250px; }
  .sub.left { left: auto; right: calc(100% + 4px); }
  .slot { position: relative; }
  .item {
    display: flex;
    align-items: center;
    gap: 9px;
    width: 100%;
    padding: 5px 9px;
    border: none;
    border-radius: 6px;
    background: transparent;
    box-shadow: none;
    text-align: left;
    font-size: 12.5px;
  }
  .item:hover:not(:disabled), .item.open {
    background: var(--accent);
    color: var(--on-accent);
    transform: none;
    box-shadow: none;
  }
  .item.danger { color: var(--del); }
  .item.danger:hover:not(:disabled) { background: var(--del); color: #fff; }
  .ic { width: 14px; display: inline-flex; opacity: 0.85; }
  .label { flex: 1; white-space: nowrap; }
  .chev { display: inline-flex; opacity: 0.7; }
  .sep { height: 1px; margin: 4px 6px; background: var(--border); }
</style>
