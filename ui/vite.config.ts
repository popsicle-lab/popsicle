import { fileURLToPath } from "node:url";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// `npm run dev` proxies the API to a running `popsicle serve` (POPSICLE_API_URL).
const api = process.env.POPSICLE_API_URL ?? "http://127.0.0.1:4100";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  resolve: { alias: { "@": fileURLToPath(new URL("./src", import.meta.url)) } },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    // The daemon only accepts its own Host/Origin (ADR-040), so the proxy presents them.
    proxy: { "/v1": { target: api, ws: true, changeOrigin: true, headers: { origin: api } } },
  },
});
