import { fileURLToPath } from "node:url";
import { svelte } from "@sveltejs/vite-plugin-svelte";
import { defineConfig } from "vitest/config";

export default defineConfig({
    plugins: [svelte({ configFile: false })],
    resolve: {
        conditions: ["browser"],
        dedupe: [
            "svelte",
            "svelte-sonner",
            "@tauri-apps/plugin-updater",
            "@tauri-apps/plugin-opener",
            "@tauri-apps/plugin-process",
        ],
        alias: {
            $lib: fileURLToPath(new URL("./src/lib", import.meta.url)),
            $utils: fileURLToPath(new URL("./utils/js", import.meta.url)),
        },
    },
    test: {
        environment: "node",
        include: ["tests/unit/**/*.test.ts"],
        pool: "forks",
        fileParallelism: false,
        maxWorkers: 1,
        retry: 0,
        clearMocks: true,
        restoreMocks: true,
        unstubGlobals: true,
        unstubEnvs: true,
        reporters: ["default", "json"],
        outputFile: { json: "target/test-results/vitest.json" },
    },
});
