// Size and visibility of the side panels: shared by every tab and kept
// between launches, so the window opens the way it was left.

export type Side = "left" | "right";

/** Width limits per panel, in px. `initial` is also what a double-click on the divider restores. */
export const PANEL: Record<Side, { min: number; max: number; initial: number }> = {
  left: { min: 180, max: 480, initial: 240 },
  right: { min: 300, max: 760, initial: 380 },
};

/** The graph never gets narrower than this because of the side panels. */
export const MIN_CENTER = 360;

const KEY = "sepia.layout";

type Layout = { left: number; right: number; showLeft: boolean; showRight: boolean };

export function clampWidth(side: Side, w: number): number {
  const { min, max } = PANEL[side];
  return Math.round(Math.min(max, Math.max(min, w)));
}

function load(): Layout {
  const fresh: Layout = { left: PANEL.left.initial, right: PANEL.right.initial, showLeft: true, showRight: true };
  try {
    const saved = JSON.parse(localStorage.getItem(KEY) ?? "null") as Partial<Layout> | null;
    if (!saved || typeof saved !== "object") return fresh;
    const width = (side: Side) => (Number.isFinite(saved[side]) ? clampWidth(side, saved[side] as number) : fresh[side]);
    return {
      left: width("left"),
      right: width("right"),
      showLeft: typeof saved.showLeft === "boolean" ? saved.showLeft : true,
      showRight: typeof saved.showRight === "boolean" ? saved.showRight : true,
    };
  } catch {
    return fresh;
  }
}

export const layout = $state<Layout>(load());

function save() {
  try {
    localStorage.setItem(KEY, JSON.stringify(layout));
  } catch {
    // storage full or unavailable: the layout just isn't remembered
  }
}

// Write shortly after the last change (a drag changes the width on every frame)
// and right away if the window goes away first.
$effect.root(() => {
  let timer: ReturnType<typeof setTimeout> | undefined;
  $effect(() => {
    JSON.stringify(layout); // track every field
    clearTimeout(timer);
    timer = setTimeout(save, 200);
  });
  const flush = () => {
    clearTimeout(timer);
    save();
  };
  window.addEventListener("pagehide", flush);
  return () => window.removeEventListener("pagehide", flush);
});
