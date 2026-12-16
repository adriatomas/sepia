import { theme } from "./theme.svelte";

// Lane colors tuned per theme: deep tones on the beige "sand", neon tones on the dark "abyss".
export const PALETTE = [
  "#1b8aa6", "#e5487d", "#8b5cf6", "#16a36a", "#e08600",
  "#e5533d", "#2f6fd6", "#7a9a12", "#c026d3", "#7a6a55",
];
export const PALETTE_DARK = [
  "#22d3ee", "#f472b6", "#a78bfa", "#34d399", "#fbbf24",
  "#fb7185", "#60a5fa", "#a3e635", "#e879f9", "#94a3b8",
];

/** Reactive: re-evaluates when the theme changes. */
export const laneColor = (i: number) => {
  const p = theme.resolved === "dark" ? PALETTE_DARK : PALETTE;
  return p[i % p.length];
};

const sameDay = (a: Date, b: Date) =>
  a.getFullYear() === b.getFullYear() && a.getMonth() === b.getMonth() && a.getDate() === b.getDate();

const timeFmt = new Intl.DateTimeFormat("en-GB", { hour: "2-digit", minute: "2-digit", hourCycle: "h23" });
const dateFmt = new Intl.DateTimeFormat("en-GB", { day: "2-digit", month: "2-digit", year: "numeric" });
const longFmt = new Intl.DateTimeFormat("en-GB", { dateStyle: "long", timeStyle: "short", hourCycle: "h23" });

export function shortDate(epochSeconds: number): string {
  const d = new Date(epochSeconds * 1000);
  return sameDay(d, new Date()) ? `today ${timeFmt.format(d)}` : dateFmt.format(d);
}

export function longDate(epochSeconds: number): string {
  return longFmt.format(new Date(epochSeconds * 1000));
}

export function initials(name: string): string {
  const parts = name.trim().split(/\s+/).filter(Boolean);
  if (parts.length === 0) return "?";
  return (parts[0][0] + (parts.length > 1 ? parts[parts.length - 1][0] : "")).toUpperCase();
}

/** Stable color for a person (no remote avatars, no network). */
export function personColor(email: string): string {
  let h = 0;
  for (let i = 0; i < email.length; i++) h = (h * 31 + email.charCodeAt(i)) >>> 0;
  return PALETTE[h % PALETTE.length];
}

export const STATUS_LABEL: Record<string, string> = {
  A: "Added", M: "Modified", D: "Deleted", R: "Renamed", C: "Copied",
  T: "Type changed", U: "Conflict", "?": "New",
};

export function splitPath(path: string): { dir: string; base: string } {
  const i = path.lastIndexOf("/");
  return i < 0 ? { dir: "", base: path } : { dir: path.slice(0, i + 1), base: path.slice(i + 1) };
}
