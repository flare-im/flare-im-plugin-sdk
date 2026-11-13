import { defineConfig } from "vitest/config";

export default defineConfig({
  test: {
    include: ["test/**/*.test.ts"],
    environment: "node",
    // The preset test runs a real Vite build and, when it can, the CLI.
    testTimeout: 120_000,
  },
});
