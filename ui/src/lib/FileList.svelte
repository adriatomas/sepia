<script lang="ts">
  import { STATUS_LABEL, splitPath } from "./format";
  import type { FileChange } from "./types";

  let {
    files,
    activePath = null,
    actionLabel = null,
    onopen,
    onaction,
    onmenu,
  }: {
    files: FileChange[];
    activePath?: string | null;
    actionLabel?: string | null;
    onopen: (f: FileChange) => void;
    onaction?: (f: FileChange) => void;
    onmenu?: (f: FileChange, x: number, y: number) => void;
  } = $props();
</script>

<ul class="files">
  {#each files as f (f.path + (f.oldPath ?? ""))}
    {@const p = splitPath(f.path)}
    <li class:active={activePath === f.path}>
      <button class="file ghost" title={f.oldPath ? `${f.oldPath} → ${f.path}` : f.path} onclick={() => onopen(f)} oncontextmenu={(e) => { if (onmenu) { e.preventDefault(); onmenu(f, e.clientX, e.clientY); } }}>
        <span class="status-letter status-{f.status}" title={STATUS_LABEL[f.status] ?? f.status}>{f.status === "?" ? "+" : f.status}</span>
        <span class="path ellipsis"><span class="faint">{p.dir}</span>{p.base}</span>
      </button>
      {#if actionLabel && onaction}
        <button class="act" onclick={() => onaction(f)}>{actionLabel}</button>
      {/if}
    </li>
  {/each}
</ul>

<style>
  .files { list-style: none; margin: 0; padding: 4px 6px; }
  li {
    display: flex;
    align-items: center;
    position: relative;
    border-radius: 7px;
    transition: background-color 0.12s, box-shadow 0.12s;
    animation: file-in 0.2s var(--ease) both;
  }
  @keyframes file-in { from { opacity: 0; transform: translateY(3px); } }
  li:hover { background: var(--bg-hover); }
  li.active {
    background: linear-gradient(90deg, color-mix(in srgb, var(--accent) 15%, transparent), color-mix(in srgb, var(--accent) 5%, transparent));
    box-shadow: inset 3px 0 0 var(--accent);
  }
  .file {
    flex: 1;
    min-width: 0;
    display: flex;
    align-items: center;
    gap: 9px;
    border-radius: 7px;
    padding: 5px 8px;
    text-align: left;
    font-size: 12.5px;
  }
  .file:hover { background: transparent !important; }
  .path { min-width: 0; }
  .act {
    opacity: 0;
    transform: translateX(6px);
    font-size: 11px;
    padding: 1px 9px;
    margin-right: 6px;
    flex: none;
    transition: opacity 0.15s, transform 0.15s var(--ease), box-shadow 0.15s;
  }
  li:hover .act { opacity: 1; transform: none; }
</style>
