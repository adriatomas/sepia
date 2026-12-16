// Light / dark mode. The preference ("system" | "light" | "dark") is stored locally;
// the resolved theme drives `data-theme` on <html>, the native window appearance and,
// inside the app, the Dock icon variant.
import { isTauri } from "./api";
import { markDark, markLight } from "./marks";

export type ThemePref = "system" | "light" | "dark";
export type Theme = "light" | "dark";

const KEY = "gitocean.theme";
const media = window.matchMedia("(prefers-color-scheme: dark)");

function storedPref(): ThemePref {
  const v = localStorage.getItem(KEY);
  return v === "light" || v === "dark" ? v : "system";
}

export const theme = $state<{ pref: ThemePref; resolved: Theme }>({ pref: storedPref(), resolved: "light" });

const resolve = (): Theme => (theme.pref === "system" ? (media.matches ? "dark" : "light") : theme.pref);

/** Apply the current preference to the document (call once before mounting). */
export function applyTheme(animate = false) {
  const root = document.documentElement;
  if (animate) {
    root.classList.add("theme-switching");
    setTimeout(() => root.classList.remove("theme-switching"), 420);
  }
  theme.resolved = resolve();
  root.dataset.theme = theme.resolved;
  const favicon = document.getElementById("favicon") as HTMLLinkElement | null;
  if (favicon) favicon.href = theme.resolved === "dark" ? markDark : markLight;
  void syncNative();
}

export function setThemePref(pref: ThemePref) {
  theme.pref = pref;
  if (pref === "system") localStorage.removeItem(KEY);
  else localStorage.setItem(KEY, pref);
  applyTheme(true);
}

media.addEventListener("change", () => {
  if (theme.pref === "system") applyTheme(true);
});

async function syncNative() {
  if (!isTauri) return;
  try {
    const { getCurrentWindow } = await import("@tauri-apps/api/window");
    await getCurrentWindow().setTheme(theme.pref === "system" ? null : theme.pref);
  } catch {
    /* older webview or missing permission: the page still themes itself */
  }
  try {
    const { invoke } = await import("@tauri-apps/api/core");
    await invoke("set_dock_icon", { dark: theme.resolved === "dark" });
  } catch {
    /* not fatal */
  }
}
