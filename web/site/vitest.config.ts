// SPDX-License-Identifier: AGPL-3.0-only
// The tests run the pages' scripts in happy-dom; the ones that build the website or
// serve it ask for Node with a comment at their top.
import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    environment: "happy-dom",
    include: ["test/**/*.test.ts"],
  },
});
