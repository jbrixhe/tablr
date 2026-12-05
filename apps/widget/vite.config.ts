import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

// One file, dist/tablr-booking.js, that a Restaurant's website loads with
// <script type="module">. It defines <tablr-booking> and carries React and its
// own stylesheet, which goes inside the element's Shadow DOM.
export default defineConfig(({ mode }) => ({
  plugins: [react(), tailwindcss()],
  // Library builds leave process.env alone; React needs it decided.
  define:
    mode === "test"
      ? {}
      : { "process.env.NODE_ENV": JSON.stringify("production") },
  build: {
    lib: {
      entry: "src/element.tsx",
      formats: ["es"],
      fileName: () => "tablr-booking.js",
    },
    cssCodeSplit: false,
  },
  test: {
    environment: "jsdom",
    setupFiles: ["./vitest.setup.ts"],
  },
}));
