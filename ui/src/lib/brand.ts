// Product name and logo used by the UI. Rename here, in crates/gitocean-core/src/lib.rs
// (APP_NAME) and in src-tauri/tauri.conf.json (productName, title).
import { theme } from "./theme.svelte";
import { markDark, markLight } from "./marks";

export const APP_NAME = "GitOcean";
export const TAGLINE = "Local Git client · no telemetry · no accounts";
/** Shown next to the name until the first stable release. */
export const STAGE = "beta";

/** Reactive: the background-less octopus mark for the current theme. */
export const logoFor = () => (theme.resolved === "dark" ? markDark : markLight);
