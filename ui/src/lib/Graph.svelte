<script lang="ts">
  // Commit graph: virtualized rows + one canvas for the lanes. Only the visible
  // window (plus a few pages around it) lives in memory on the UI side; the full
  // laid-out history stays in Rust.
  import { untrack } from "svelte";
  import { call } from "./api";
  import { laneColor, shortDate, initials, personColor } from "./format";
  import { theme } from "./theme.svelte";
  import type { GraphPage, GraphRow, RefTarget, Selection } from "./types";
  import Icon from "./Icon.svelte";
  import { toastError } from "./toast.svelte";

  let {
    repoPath,
    generation,
    selected,
    wipCount,
    headSha,
    onselect,
    onrowmenu,
    onrefmenu,
    active = true,
  }: {
    repoPath: string;
    generation: number;
    selected: Selection;
    wipCount: number;
    headSha?: string;
    onselect: (s: Selection) => void;
    onrowmenu?: (row: GraphRow, x: number, y: number) => void;
    onrefmenu?: (ref: RefTarget, x: number, y: number) => void;
    /** false while another view covers the graph: arrow keys belong to that view */
    active?: boolean;
  } = $props();

  const ROW_H = 28;
  const PAGE = 200;
  const OVERSCAN = 12;
  const LANE_W = 16;
  const LANE_PAD = 8;
  const KEEP_PAGES = 4;

  let pages = new Map<number, GraphRow[]>();
  let inflight = new Set<number>();
  let version = $state(0); // bumps whenever `pages` changes
  let loaded = $state(0);
  let total = $state(0); // commit count from git, so the scrollbar spans all history
  let hasMore = $state(true);
  let maxLanes = $state(1);
  let scrollTop = $state(0);
  let viewportH = $state(600);
  let viewport: HTMLDivElement | undefined = $state();
  let canvas: HTMLCanvasElement | undefined = $state();
  let currentGen = -1;

  const wip = $derived(wipCount > 0);
  const offset = $derived(wip ? 1 : 0);
  const known = $derived(Math.max(loaded, total));
  const displayCount = $derived(offset + known + (hasMore && total === 0 ? 1 : 0));
  const graphW = $derived(Math.min(400, Math.max(56, LANE_PAD * 2 + maxLanes * LANE_W)));
  const first = $derived(Math.max(0, Math.floor(scrollTop / ROW_H) - OVERSCAN));
  const last = $derived(Math.min(displayCount - 1, Math.ceil((scrollTop + viewportH) / ROW_H) + OVERSCAN));

  function rowAt(r: number): GraphRow | undefined {
    return pages.get(Math.floor(r / PAGE))?.[r % PAGE];
  }

  async function ensurePage(p: number, reset = false) {
    if (!reset && (pages.has(p) || inflight.has(p))) return;
    const gen = currentGen;
    inflight.add(p);
    try {
      const res = await call<GraphPage>("repo.graph", { repo: repoPath, skip: p * PAGE, limit: PAGE, reset });
      if (gen !== currentGen) return;
      pages.set(p, res.rows);
      loaded = Math.max(loaded, res.loaded);
      hasMore = res.hasMore;
      for (const row of res.rows) if (row.width > maxLanes) maxLanes = row.width;
      if (p === 0 && selected === null) {
        if (wipCount > 0) onselect({ kind: "wip" });
        else if (res.rows[0]) onselect({ kind: "commit", sha: res.rows[0].sha });
      }
      if (reset && res.hasMore) {
        call<{ count: number }>("repo.graphCount", { repo: repoPath })
          .then((c) => { if (gen === currentGen) total = c.count; })
          .catch(() => {});
      }
      evict();
      version++;
    } catch (e) {
      if (gen === currentGen) toastError(e);
    } finally {
      inflight.delete(p);
    }
  }

  function evict() {
    const pFirst = Math.floor(Math.max(0, first - offset) / PAGE);
    const pLast = Math.floor(Math.max(0, last - offset) / PAGE);
    for (const p of pages.keys()) {
      if (p !== 0 && (p < pFirst - KEEP_PAGES || p > pLast + KEEP_PAGES)) pages.delete(p);
    }
  }

  // Reset when the repository or its refs change (only those two are tracked).
  $effect(() => {
    const gen = generation;
    void repoPath;
    untrack(() => {
      currentGen = gen;
      pages = new Map();
      inflight = new Set();
      loaded = 0;
      total = 0;
      hasMore = true;
      maxLanes = 1;
      version++;
      ensurePage(0, true);
    });
  });

  // Fetch whatever the viewport needs.
  $effect(() => {
    void version;
    if (loaded === 0 && hasMore) return; // first page still loading
    const rFirst = Math.max(0, first - offset);
    const rLast = Math.max(0, last - offset);
    for (let p = Math.floor(rFirst / PAGE); p <= Math.floor(rLast / PAGE); p++) {
      if (p * PAGE < known) ensurePage(p);
    }
    if (hasMore && total === 0 && rLast >= loaded - 20) ensurePage(Math.floor(loaded / PAGE));
  });

  type Visible = { i: number; kind: "wip" } | { i: number; kind: "row"; row: GraphRow } | { i: number; kind: "loading" };

  const visible = $derived.by((): Visible[] => {
    void version;
    const out: Visible[] = [];
    for (let i = first; i <= last; i++) {
      if (wip && i === 0) out.push({ i, kind: "wip" });
      else {
        const row = rowAt(i - offset);
        out.push(row ? { i, kind: "row", row } : { i, kind: "loading" });
      }
    }
    return out;
  });

  // The WIP node sits on HEAD's lane (looked up in the first page).
  const headLane = $derived.by(() => {
    void version;
    const head = headSha ? pages.get(0)?.find((r) => r.sha === headSha) : undefined;
    return head ? head.lane : 0;
  });

  // Draw the lanes for the visible window.
  $effect(() => {
    const items = visible;
    const w = graphW;
    const hl = headLane;
    const cv = canvas;
    if (!cv) return;
    const dpr = window.devicePixelRatio || 1;
    const h = items.length * ROW_H;
    cv.width = Math.ceil(w * dpr);
    cv.height = Math.ceil(h * dpr);
    cv.style.width = `${w}px`;
    cv.style.height = `${h}px`;
    const ctx = cv.getContext("2d");
    if (!ctx) return;
    ctx.setTransform(dpr, 0, 0, dpr, 0, 0);
    ctx.clearRect(0, 0, w, h);
    ctx.lineWidth = 2;
    ctx.lineCap = "round";
    const x = (lane: number) => LANE_PAD + lane * LANE_W + LANE_W / 2;
    void theme.resolved; // redraw on theme change
    const styles = getComputedStyle(cv);
    const bg = styles.getPropertyValue("--bg").trim() || "#ffffff";
    const nodeShadow = styles.getPropertyValue("--node-shadow").trim() || "rgba(15,23,42,.28)";
    const glow = styles.getPropertyValue("--node-glow").trim() === "1";

    items.forEach((it, k) => {
      const y0 = k * ROW_H;
      const ym = y0 + ROW_H / 2;
      if (it.kind === "wip") {
        const r0 = rowAt(0);
        const onHead = !!r0 && !!headSha && r0.sha === headSha;
        ctx.strokeStyle = laneColor(onHead ? r0.color : 0);
        ctx.setLineDash([3, 3]);
        if (onHead) line(ctx, x(hl), ym, x(hl), y0 + ROW_H);
        ctx.beginPath();
        ctx.arc(x(hl), ym, 6, 0, Math.PI * 2);
        ctx.stroke();
        ctx.setLineDash([]);
        return;
      }
      if (it.kind !== "row") return;
      const row = it.row;
      for (const s of row.segments) {
        ctx.strokeStyle = laneColor(s.color);
        if (s.half === "top") curve(ctx, x(s.from), y0, x(s.to), ym);
        else curve(ctx, x(s.from), ym, x(s.to), y0 + ROW_H);
      }
      if (wip && it.i === offset && row.sha === headSha) {
        ctx.strokeStyle = laneColor(row.color);
        ctx.setLineDash([3, 3]);
        line(ctx, x(row.lane), y0, x(row.lane), ym);
        ctx.setLineDash([]);
      }
      const cx = x(row.lane);
      const color = laneColor(row.color);
      const merge = row.parents.length > 1;
      const r = merge ? 4.2 : 6.8;
      if (row.sha === headSha) {
        // soft halo behind HEAD
        ctx.beginPath();
        ctx.arc(cx, ym, 11, 0, Math.PI * 2);
        ctx.fillStyle = `${color}26`;
        ctx.fill();
      }
      // drop shadow + white rim give the node some depth
      ctx.save();
      ctx.shadowColor = nodeShadow;
      ctx.shadowBlur = 4;
      ctx.shadowOffsetY = 1;
      ctx.beginPath();
      ctx.arc(cx, ym, r + 1.8, 0, Math.PI * 2);
      ctx.fillStyle = bg;
      ctx.fill();
      ctx.restore();
      const grad = ctx.createRadialGradient(cx - r * 0.35, ym - r * 0.45, r * 0.1, cx, ym, r);
      grad.addColorStop(0, glow ? "#ffffff80" : "#ffffffb0");
      grad.addColorStop(0.35, color);
      grad.addColorStop(1, color);
      ctx.save();
      if (glow) {
        // neon look on the dark theme
        ctx.shadowColor = color;
        ctx.shadowBlur = 10;
      }
      ctx.beginPath();
      ctx.arc(cx, ym, r, 0, Math.PI * 2);
      ctx.fillStyle = grad;
      ctx.fill();
      ctx.restore();
      if (row.sha === headSha) {
        ctx.beginPath();
        ctx.arc(cx, ym, 9.8, 0, Math.PI * 2);
        ctx.strokeStyle = color;
        ctx.lineWidth = 1.6;
        ctx.stroke();
      }
      ctx.lineWidth = 2;
    });
  });

  function line(ctx: CanvasRenderingContext2D, x1: number, y1: number, x2: number, y2: number) {
    ctx.beginPath();
    ctx.moveTo(x1, y1);
    ctx.lineTo(x2, y2);
    ctx.stroke();
  }

  function curve(ctx: CanvasRenderingContext2D, x1: number, y1: number, x2: number, y2: number) {
    ctx.beginPath();
    ctx.moveTo(x1, y1);
    if (x1 === x2) ctx.lineTo(x2, y2);
    else {
      const my = (y1 + y2) / 2;
      ctx.bezierCurveTo(x1, my, x2, my, x2, y2);
    }
    ctx.stroke();
  }

  function isSelected(it: Visible): boolean {
    if (!selected) return false;
    if (it.kind === "wip") return selected.kind === "wip";
    return it.kind === "row" && selected.kind === "commit" && selected.sha === it.row.sha;
  }

  function selectedIndex(): number | null {
    if (!selected) return null;
    if (selected.kind === "wip") return wip ? 0 : null;
    for (const [p, rows] of pages) {
      const k = rows.findIndex((r) => r.sha === selected.sha);
      if (k >= 0) return offset + p * PAGE + k;
    }
    return null;
  }

  function selectIndex(i: number) {
    if (i < 0 || i >= offset + known) return;
    if (wip && i === 0) onselect({ kind: "wip" });
    else {
      const row = rowAt(i - offset);
      if (row) onselect({ kind: "commit", sha: row.sha });
      else return;
    }
    scrollIntoView(i);
  }

  function scrollIntoView(i: number, center = false) {
    if (!viewport) return;
    const top = i * ROW_H;
    if (center) viewport.scrollTop = Math.max(0, top - viewportH / 2);
    else if (top < viewport.scrollTop) viewport.scrollTop = top;
    else if (top + ROW_H > viewport.scrollTop + viewportH) viewport.scrollTop = top + ROW_H - viewportH;
  }

  /** Scroll to a commit (loading history if needed) and select it. */
  export async function revealSha(sha: string) {
    try {
      const res = await call<{ index: number | null; loaded: number }>("repo.graphFind", { repo: repoPath, sha });
      if (res.index === null) return;
      loaded = Math.max(loaded, res.loaded);
      onselect({ kind: "commit", sha });
      scrollIntoView(res.index + offset, true);
      version++;
    } catch (e) {
      toastError(e);
    }
  }

  function onKey(e: KeyboardEvent) {
    if (!active) return;
    const t = e.target as HTMLElement | null;
    if (t && (t.tagName === "INPUT" || t.tagName === "TEXTAREA")) return;
    if (e.metaKey || e.ctrlKey || e.altKey) return;
    const down = e.key === "ArrowDown" || e.key === "j";
    const up = e.key === "ArrowUp" || e.key === "k";
    if (!down && !up) return;
    const i = selectedIndex();
    if (i === null) return;
    e.preventDefault();
    selectIndex(i + (down ? 1 : -1));
  }

  function onContext(e: MouseEvent, it: Visible) {
    if (it.kind !== "row") return;
    e.preventDefault();
    const row = it.row;
    onselect({ kind: "commit", sha: row.sha });
    const onPill = (e.target as HTMLElement | null)?.closest(".pill");
    const r = row.refs[0];
    if (onPill && r && onrefmenu) {
      const target: RefTarget =
        r.kind === "tag" ? { kind: "tag", name: r.name, sha: row.sha }
        : r.kind === "remote" ? { kind: "remote", name: r.name, sha: row.sha }
        : { kind: "local", name: r.name, sha: row.sha, isHead: r.kind === "head" };
      onrefmenu(target, e.clientX, e.clientY);
    } else onrowmenu?.(row, e.clientX, e.clientY);
  }

  function refTitle(row: GraphRow) {
    return row.refs.map((r) => `${r.kind === "tag" ? "tag " : r.kind === "remote" ? "remote " : ""}${r.name}`).join("\n");
  }
</script>

<svelte:window onkeydown={onKey} />

<div class="graph" style:--graph-w="{graphW}px">
  <div class="header">
    <div>Branch / tag</div>
    <div>Graph</div>
    <div>Message</div>
    <div>Author</div>
    <div>Date</div>
    <div>SHA</div>
  </div>
  <div
    class="viewport"
    bind:this={viewport}
    bind:clientHeight={viewportH}
    onscroll={(e) => (scrollTop = (e.currentTarget as HTMLDivElement).scrollTop)}
  >
    <div class="content" style:height="{displayCount * ROW_H}px">
      <canvas bind:this={canvas} class="lanes" style:top="{first * ROW_H}px"></canvas>
      {#each visible as it (it.kind === "row" ? it.row.sha : `${it.kind}-${it.i}`)}
        <!-- Rows are not focusable on purpose (focus would scroll the clipped centre
             column); keyboard selection is global: ↑/↓ and J/K. -->
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_interactive_supports_focus -->
        <div
          class="row"
          class:selected={isSelected(it)}
          class:head={it.kind === "row" && it.row.sha === headSha}
          style:top="{it.i * ROW_H}px"
          role="row"
          onclick={() => selectIndex(it.i)}
          oncontextmenu={(e) => onContext(e, it)}
        >
          {#if it.kind === "wip"}
            <div class="refs"></div>
            <div></div>
            <div class="msg wip"><span class="mono">// WIP</span> <span class="muted">{wipCount} {wipCount === 1 ? "change" : "changes"}</span></div>
            <div></div><div></div><div></div>
          {:else if it.kind === "row"}
            {@const row = it.row}
            <div class="refs" title={refTitle(row)}>
              {#if row.refs.length}
                {@const r = row.refs[0]}
                <span class="pill" class:is-head={r.kind === "head"} style:--c={laneColor(row.color)}>
                  {#if r.kind === "head"}<Icon name="check" size={11} />{:else if r.kind === "remote"}<Icon name="cloud" size={11} />{:else if r.kind === "tag"}<Icon name="tag" size={11} />{:else}<Icon name="branch" size={11} />{/if}
                  <span class="ellipsis">{r.name}</span>
                </span>
                {#if row.refs.length > 1}<span class="more">+{row.refs.length - 1}</span>{/if}
              {/if}
            </div>
            <div></div>
            <div class="msg ellipsis">{row.subject}</div>
            <div class="author ellipsis">
              <span class="avatar" style:background={personColor(row.email)}>{initials(row.author)}</span>
              <span class="ellipsis">{row.author}</span>
            </div>
            <div class="date muted">{shortDate(row.time)}</div>
            <div class="sha mono faint">{row.short}</div>
          {:else}
            <div></div><div></div><div class="msg" aria-label="Loading…"><span class="skeleton"></span></div><div><span class="skeleton" style:width="70%"></span></div><div><span class="skeleton" style:width="50%"></span></div><div></div>
          {/if}
        </div>
      {/each}
    </div>
  </div>
</div>

<style>
  .graph {
    --refs-w: 170px;
    --cols: var(--refs-w) var(--graph-w) minmax(200px, 1fr) 160px 104px 70px;
    display: flex;
    flex-direction: column;
    height: 100%;
    min-width: 0;
  }
  /* Narrow centre column: drop SHA, then date, then author. */
  @container (max-width: 900px) {
    .graph { --cols: var(--refs-w) var(--graph-w) minmax(160px, 1fr) 150px 96px; }
    .header > div:nth-child(6), .row > div:nth-child(6) { display: none; }
  }
  @container (max-width: 760px) {
    .graph { --cols: var(--refs-w) var(--graph-w) minmax(140px, 1fr) 140px; }
    .header > div:nth-child(5), .row > div:nth-child(5) { display: none; }
  }
  @container (max-width: 600px) {
    .graph { --refs-w: 130px; --cols: var(--refs-w) var(--graph-w) minmax(120px, 1fr); }
    .header > div:nth-child(4), .row > div:nth-child(4) { display: none; }
  }
  .header {
    display: grid;
    grid-template-columns: var(--cols);
    height: 30px;
    align-items: center;
    font-size: 10.5px;
    font-weight: 650;
    text-transform: uppercase;
    letter-spacing: 0.06em;
    color: var(--text-3);
    background: linear-gradient(180deg, var(--bg), var(--bg-2));
    border-bottom: 1px solid var(--border);
    box-shadow: 0 2px 6px rgba(var(--shadow-rgb), 0.04);
    position: relative;
    z-index: 2;
    flex: none;
  }
  .header > div { padding: 0 10px; white-space: nowrap; overflow: hidden; }
  .viewport { flex: 1; overflow-y: auto; overflow-x: clip; position: relative; outline: none; }
  .content { position: relative; }
  .lanes { position: absolute; left: var(--refs-w); pointer-events: none; z-index: 1; }
  .row {
    position: absolute;
    left: 0;
    right: 0;
    height: var(--row-h);
    display: grid;
    grid-template-columns: var(--cols);
    align-items: center;
    cursor: default;
    outline: none;
    transition: background-color 0.14s ease, box-shadow 0.14s ease;
  }
  .row:hover { background: var(--bg-hover); }
  .row.selected {
    background: linear-gradient(90deg, color-mix(in srgb, var(--accent) 16%, transparent), color-mix(in srgb, var(--accent) 7%, transparent) 60%, color-mix(in srgb, var(--accent) 3%, transparent));
    box-shadow: inset 3px 0 0 var(--accent), inset 0 1px 0 color-mix(in srgb, var(--accent) 12%, transparent), inset 0 -1px 0 color-mix(in srgb, var(--accent) 12%, transparent);
  }
  :global(:root[data-theme="dark"]) .row.selected {
    box-shadow: inset 3px 0 0 var(--accent), inset 12px 0 18px -12px color-mix(in srgb, var(--accent) 55%, transparent),
      inset 0 1px 0 color-mix(in srgb, var(--accent) 18%, transparent), inset 0 -1px 0 color-mix(in srgb, var(--accent) 18%, transparent);
  }
  :global(:root[data-theme="dark"]) .pill.is-head { color: #04121f; text-shadow: none; }
  .row > div { padding: 0 10px; min-width: 0; }
  .row.head .msg { font-weight: 650; }
  .msg.wip { color: var(--text-2); font-style: italic; }
  .refs { display: flex; align-items: center; gap: 4px; }
  .pill {
    display: inline-flex;
    align-items: center;
    gap: 4px;
    max-width: 128px;
    padding: 1px 8px 1px 7px;
    border-radius: 11px;
    font-size: 11.5px;
    font-weight: 550;
    color: color-mix(in srgb, var(--c) 72%, var(--pill-ink));
    background: linear-gradient(180deg, color-mix(in srgb, var(--c) 10%, var(--pill-base)), color-mix(in srgb, var(--c) 20%, var(--pill-base)));
    border: 1px solid color-mix(in srgb, var(--c) 40%, var(--pill-base));
    box-shadow: 0 1px 2px rgba(var(--shadow-rgb), 0.08), inset 0 1px 0 var(--hl);
    transition: transform 0.15s var(--ease), box-shadow 0.15s;
  }
  .row:hover .pill { transform: translateY(-0.5px); box-shadow: 0 2px 5px rgba(var(--shadow-rgb), 0.12), inset 0 1px 0 var(--hl); }
  .pill.is-head {
    font-weight: 700;
    color: #fff;
    background: linear-gradient(180deg, color-mix(in srgb, var(--c) 80%, #ffffff), var(--c));
    border-color: color-mix(in srgb, var(--c) 85%, #000000);
    box-shadow: 0 1px 4px color-mix(in srgb, var(--c) 45%, transparent), 0 0 0 3px color-mix(in srgb, var(--c) 14%, transparent);
    text-shadow: 0 1px 0 rgba(0, 0, 0, 0.15);
  }
  .more {
    font-size: 10.5px;
    color: var(--text-2);
    background: var(--bg-3);
    border-radius: 8px;
    padding: 0 5px;
    box-shadow: var(--shadow-inset);
  }
  .author { display: flex; align-items: center; gap: 7px; color: var(--text-2); }
  .avatar {
    width: 19px;
    height: 19px;
    border-radius: 50%;
    color: #fff;
    box-shadow: 0 1px 3px rgba(var(--shadow-rgb), 0.25), inset 0 1px 0 rgba(255, 255, 255, 0.35);
    background-image: linear-gradient(180deg, rgba(255, 255, 255, 0.22), rgba(0, 0, 0, 0.08)) !important;
    text-shadow: 0 1px 0 rgba(0, 0, 0, 0.18);
    font-size: 9px;
    font-weight: 700;
    display: inline-flex;
    align-items: center;
    justify-content: center;
    flex: none;
  }
  .date { font-size: 12px; white-space: nowrap; }
  .sha { font-size: 11.5px; }
</style>
