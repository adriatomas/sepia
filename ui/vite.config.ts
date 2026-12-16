import { defineConfig } from "vite";
import { svelte } from "@sveltejs/vite-plugin-svelte";

// In the browser (dev bridge mode) the RPC goes to tools/devbridge on :7777.
export default defineConfig({
  plugins: [svelte()],
  clearScreen: false,
  server: {
    port: 5174,
    strictPort: true,
    proxy: { "/rpc": "http://127.0.0.1:7777" },
  },
  build: {
    target: "safari15",
    sourcemap: false,
    cssCodeSplit: false,
    chunkSizeWarningLimit: 300,
  },
});
