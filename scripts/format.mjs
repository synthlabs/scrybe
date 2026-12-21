import { execFileSync, spawnSync } from "node:child_process";
import { lstatSync } from "node:fs";
import { fileURLToPath, pathToFileURL } from "node:url";

const configFiles = new Set([
    ".prettierrc",
    "README.md",
    "components.json",
    "package.json",
    "playwright.config.ts",
    "project.inlang/settings.json",
    "src-tauri/tauri.conf.json",
    "tsconfig.json",
    "vite.config.js",
    "vitest.config.ts",
]);

/** @param {string} file */
export function shouldFormat(file) {
    if (
        file === "src/lib/bindings.ts" ||
        file.startsWith("src/lib/paraglide/")
    ) {
        return false;
    }
    return (
        configFiles.has(file) ||
        /^(src|tests|scripts)\/.*\.(svelte|ts|js|mjs|css|json|md)$/.test(
            file,
        ) ||
        /^(\.vscode|messages|src-tauri\/capabilities)\/.*\.json$/.test(file)
    );
}

function trackedFiles() {
    return execFileSync("git", ["ls-files", "-z"], { encoding: "utf8" })
        .split("\0")
        .filter(shouldFormat)
        .filter((file) => lstatSync(file, { throwIfNoEntry: false })?.isFile());
}

/** @param {string} mode */
export function runPrettier(mode, files = trackedFiles()) {
    if (mode !== "--check" && mode !== "--write") {
        throw new Error("Usage: node scripts/format.mjs --check|--write");
    }
    if (!files.length) return 0;

    const cli = fileURLToPath(import.meta.resolve("prettier/bin/prettier.cjs"));
    const result = spawnSync(process.execPath, [cli, mode, ...files], {
        stdio: "inherit",
    });
    if (result.error) throw result.error;
    return result.status ?? 1;
}

if (
    process.argv[1] &&
    import.meta.url === pathToFileURL(process.argv[1]).href
) {
    process.exitCode = runPrettier(process.argv[2]);
}
