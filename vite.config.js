import { defineConfig, searchForWorkspaceRoot } from "vite";
import { sveltekit } from "@sveltejs/kit/vite";
import adapter from "@sveltejs/adapter-static";
import { vitePreprocess } from "@sveltejs/vite-plugin-svelte";
import { existsSync } from "node:fs";
import tailwindcss from "@tailwindcss/vite";
import { defineParaglide } from "@synthlabs/i18n";

const internalEnabled =
    process.env.ENABLE_INTERNAL === "1" &&
    existsSync("./internal/frontend/index.ts");
const internalEntry = internalEnabled
    ? "./internal/frontend/index.ts"
    : "./src/lib/internal/index.ts";
const internalDirectory = internalEnabled
    ? "./internal/frontend"
    : "./src/lib/internal";

const host = process.env.TAURI_DEV_HOST;

// https://vitejs.dev/config/
export default defineConfig(async () => ({
    resolve: { dedupe: ["svelte-sonner"] },
    plugins: [
        sveltekit({
            adapter: adapter(),
            preprocess: vitePreprocess(),
            alias: {
                $lib: "./src/lib",
                "$lib/*": "./src/lib/*",
                $utils: "./utils/js",
                "$utils/*": "./utils/js/*",
                $internal: internalEntry,
                "$internal/*": internalDirectory + "/*",
            },
        }),
        tailwindcss(),
        defineParaglide(),
    ],

    // Vite options tailored for Tauri development and only applied in `tauri dev` or `tauri build`
    //
    // 1. prevent vite from obscuring rust errors
    clearScreen: false,
    // 2. tauri expects a fixed port, fail if that port is not available
    server: {
        port: 1420,
        strictPort: true,
        host: host || false,
        hmr: host
            ? {
                  protocol: "ws",
                  host,
                  port: 1421,
              }
            : undefined,
        watch: {
            // 3. tell vite to ignore Rust/Python build artifacts and `src-tauri`
            ignored: [
                "**/src-tauri/**",
                "**/target/**",
                "**/.venv/**",
                "**/.venv-native/**",
            ],
        },
        fs: {
            allow: [
                // search up for workspace root
                searchForWorkspaceRoot(process.cwd()),
            ],
        },
    },
}));
