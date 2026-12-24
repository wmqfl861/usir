// SPDX-License-Identifier: AGPL-3.0-only
// The build that usir_synapse.governance.console serves at /admin/: static files only,
// no inline script or style (the module's Content-Security-Policy allows neither), and
// file names below assets/ that carry a hash of their content (cached for a year).
import { defineConfig } from "vitest/config";

export default defineConfig({
  base: "/admin/",
  build: {
    outDir: "dist",
    assetsDir: "assets",
    target: "es2022",
    sourcemap: false,
    assetsInlineLimit: 0,
    modulePreload: { polyfill: false },
  },
  test: {
    environment: "happy-dom",
    include: ["test/**/*.test.{ts,tsx}"],
    setupFiles: ["test/setup.ts"],
  },
});
