import { mount } from "svelte";
import App from "./App.svelte";
import { applyTheme } from "./lib/theme.svelte";
import "./app.css";

applyTheme(); // before the first paint: no light flash in dark mode
mount(App, { target: document.getElementById("app")! });
