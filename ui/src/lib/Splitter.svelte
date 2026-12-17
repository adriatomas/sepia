<script lang="ts">
  // Draggable divider in the gap beside a side panel. It sits in the panel's
  // grid area (the grid is its containing block) and hangs over the gap.
  import type { Side } from "./layout.svelte";

  let {
    side,
    width,
    min,
    max,
    initial,
    label,
    onresize,
    ondragging,
  }: {
    /** which panel it resizes: the left one grows to the right, the right one to the left */
    side: Side;
    /** the panel's width as shown now */
    width: number;
    min: number;
    /** widest the panel can be right now (leaves room for the graph) */
    max: number;
    /** width a double-click restores */
    initial: number;
    label: string;
    onresize: (w: number) => void;
    ondragging?: (on: boolean) => void;
  } = $props();

  let dragging = $state(false);
  const clamp = (w: number) => Math.round(Math.min(max, Math.max(min, w)));

  function down(e: PointerEvent) {
    if (e.button !== 0) return;
    e.preventDefault();
    const el = e.currentTarget as HTMLElement;
    el.setPointerCapture(e.pointerId);
    const startX = e.clientX;
    const startW = width;
    const dir = side === "left" ? 1 : -1;
    dragging = true;
    ondragging?.(true);
    document.body.classList.add("col-resizing");
    const move = (ev: PointerEvent) => onresize(clamp(startW + dir * (ev.clientX - startX)));
    const up = () => {
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      dragging = false;
      ondragging?.(false);
      document.body.classList.remove("col-resizing");
    };
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
  }

  function key(e: KeyboardEvent) {
    const step = e.shiftKey ? 48 : 16;
    const grow = side === "left" ? "ArrowRight" : "ArrowLeft";
    const shrink = side === "left" ? "ArrowLeft" : "ArrowRight";
    if (e.key === grow) onresize(clamp(width + step));
    else if (e.key === shrink) onresize(clamp(width - step));
    else if (e.key === "Home") onresize(clamp(min));
    else if (e.key === "End") onresize(clamp(max));
    else if (e.key === "Enter") onresize(clamp(initial));
    else return;
    e.preventDefault();
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_no_noninteractive_element_interactions -->
<div
  class="split at-{side}"
  class:dragging
  role="separator"
  aria-orientation="vertical"
  aria-label={label}
  aria-valuemin={min}
  aria-valuemax={max}
  aria-valuenow={width}
  tabindex="0"
  title="Drag to resize · double-click to reset"
  onpointerdown={down}
  ondblclick={() => onresize(clamp(initial))}
  onkeydown={key}
></div>

<style>
  .split {
    position: absolute;
    top: 0;
    bottom: 0;
    width: 10px;
    z-index: 6;
    cursor: col-resize;
    touch-action: none;
    outline: none;
  }
  /* centred on the 8px gap next to the panel */
  .split.at-left { grid-area: left; right: -9px; }
  .split.at-right { grid-area: right; left: -9px; }
  .split::after {
    content: "";
    position: absolute;
    top: 10px;
    bottom: 10px;
    left: 4px;
    width: 2px;
    border-radius: 2px;
    background: var(--accent);
    opacity: 0;
    transform: scaleY(0.6);
    transition: opacity 0.15s var(--ease), transform 0.22s var(--ease);
  }
  .split:hover::after { opacity: 0.55; transform: none; transition-delay: 0.12s; }
  .split:focus-visible::after,
  .split.dragging::after { opacity: 1; transform: none; transition-delay: 0s; }
  :global(body.col-resizing),
  :global(body.col-resizing *) { cursor: col-resize !important; user-select: none !important; }
</style>
