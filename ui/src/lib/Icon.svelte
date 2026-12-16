<script lang="ts">
  // Hand-drawn 16×16 stroke icons (no icon font, no network).
  let { name, size = 14 }: { name: string; size?: number } = $props();

  const PATHS: Record<string, string> = {
    branch: "M5 3v10M5 13a1.5 1.5 0 1 0 0 .01M5 3a1.5 1.5 0 1 0 0 .01M11 5a1.5 1.5 0 1 0 0 .01M11 6.5c0 3-6 2.5-6 5",
    cloud: "M4.5 12h7a2.5 2.5 0 0 0 .3-5A3.5 3.5 0 0 0 5 6.2 2.9 2.9 0 0 0 4.5 12z",
    tag: "M2.5 2.5h5l6 6-5 5-6-6zM5.5 5.5h.01",
    stash: "M2.5 5.5h11v7h-11zM4 3h8M5.5 8.5h5",
    check: "M3 8.5l3 3 7-7",
    down: "M8 2.5v9M4 8l4 4 4-4M3 14h10",
    up: "M8 13.5v-9M4 8l4-4 4 4M3 2h10",
    fetch: "M13 8a5 5 0 1 1-1.5-3.6M13 2.5V5h-2.5",
    plus: "M8 3v10M3 8h10",
    minus: "M3 8h10",
    close: "M4 4l8 8M12 4l-8 8",
    folder: "M2 4.5h4l1.5 1.5H14v6.5H2z",
    chevron: "M6 4l4 4-4 4",
    commit: "M8 5.5a2.5 2.5 0 1 1 0 5 2.5 2.5 0 0 1 0-5zM8 1v4.5M8 10.5V15",
    copy: "M5.5 5.5h7v7h-7zM3.5 10.5v-7h7",
    file: "M4 2h5l3 3v9H4zM9 2v3h3",
    search: "M7 2.5a4.5 4.5 0 1 1 0 9 4.5 4.5 0 0 1 0-9zM10.5 10.5 14 14",
    sun: "M8 5a3 3 0 1 1 0 6 3 3 0 0 1 0-6zM8 1.5v1.5M8 13v1.5M1.5 8H3M13 8h1.5M3.4 3.4l1 1M11.6 11.6l1 1M3.4 12.6l1-1M11.6 4.4l1-1",
    trash: "M3 4.5h10M6.5 4.5V3h3v1.5M4.5 4.5l.7 9h5.6l.7-9M6.8 7v4.5M9.2 7v4.5",
    undo: "M5.5 3.5 2.5 6.5l3 3M2.5 6.5H10a3.5 3.5 0 0 1 0 7H7",
    redo: "M10.5 3.5l3 3-3 3M13.5 6.5H6a3.5 3.5 0 0 0 0 7h3",
    merge: "M5 2.5v11M5 4.5c0 4 6 3 6 7M11 11.5v2",
    edit: "M3 13l.6-2.6L10.5 3.5l2 2-6.9 6.9zM9.5 4.5l2 2",
    cherry: "M5 10.5a2.3 2.3 0 1 1 0 4.6 2.3 2.3 0 0 1 0-4.6zM11 9.5a2.3 2.3 0 1 1 0 4.6 2.3 2.3 0 0 1 0-4.6zM5.5 10.6C6 6 8 3.5 12 2.5M10.8 9.6C10.5 6.5 11 4 12 2.5",
    patch: "M4 2h5l3 3v9H4zM6 8h4M8 6v4M6 11.5h4",
    worktree: "M2 4.5h4l1.5 1.5H14v6.5H2zM8 8.5v3M6.5 10h3",
    pop: "M2.5 7.5h11v5h-11zM8 6V1.5M5.8 3.7 8 1.5l2.2 2.2",
    moon: "M13.5 9.5A5.5 5.5 0 0 1 6.5 2.5a5.5 5.5 0 1 0 7 7z",
    auto: "M8 2a6 6 0 1 1 0 12A6 6 0 0 1 8 2zM8 2v12",
    terminal: "M2 3h12v10H2zM4.5 6.5 6.5 8.5l-2 2M8 10.5h3",
    pr: "M4.5 2.5v11M4.5 2.5a1.5 1.5 0 1 0 0 .01M4.5 13.5a1.5 1.5 0 1 0 0 .01M11.5 13.5a1.5 1.5 0 1 0 0 .01M11.5 12V6.5a2 2 0 0 0-2-2H7M8.5 3 7 4.5 8.5 6",
    external: "M9 2.5h4.5V7M13.5 2.5 7.5 8.5M12 9.5v4H2.5V4h4",
    refresh: "M13 8a5 5 0 1 1-1.5-3.6M13 2.5V5h-2.5",
    clear: "M8 2.5a5.5 5.5 0 1 1 0 11 5.5 5.5 0 0 1 0-11zM4.1 4.1l7.8 7.8",
    user: "M8 2.5a2.75 2.75 0 1 1 0 5.5 2.75 2.75 0 0 1 0-5.5zM3 13.5c.6-2.6 2.6-4 5-4s4.4 1.4 5 4",
    key: "M10 2.5a3.5 3.5 0 1 1-3.2 4.9L2.5 11.7V13.5h2v-1.5H6v-1.5h1.5l1.1-1.1A3.5 3.5 0 0 1 10 2.5zM10.8 5.2h.01",
  };
</script>

<svg width={size} height={size} viewBox="0 0 16 16" fill="none" stroke="currentColor"
  stroke-width="1.5" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true">
  <path d={PATHS[name] ?? ""} />
</svg>
