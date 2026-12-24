import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { fileURLToPath } from "node:url";
import { test } from "vitest";
import viteConfig from "../../vite.config.js";

const repoRoot = fileURLToPath(new URL("../..", import.meta.url));
const devServerScript = fileURLToPath(
    new URL("../support/browser/dev-server.mjs", import.meta.url),
);

test("vite config ignores Rust and Python workspace build directories", async () => {
    const resolved =
        typeof viteConfig === "function"
            ? await viteConfig({ command: "serve", mode: "development" })
            : viteConfig;
    const ignored = resolved.server?.watch?.ignored;
    assert.ok(Array.isArray(ignored), "expected server.watch.ignored array");
    for (const pattern of [
        "**/src-tauri/**",
        "**/target/**",
        "**/.venv/**",
        "**/.venv-native/**",
    ]) {
        assert.ok(
            ignored.includes(pattern),
            `expected server.watch.ignored to include ${pattern}`,
        );
    }
});

test("browser dev-server binds an ephemeral port without stalling on workspace files", async () => {
    const child = spawn(
        process.execPath,
        [devServerScript, "--host", "127.0.0.1", "--port", "0"],
        {
            cwd: repoRoot,
            env: { ...process.env, ENABLE_INTERNAL: "0" },
            stdio: ["ignore", "pipe", "pipe"],
        },
    );

    let stdout = "";
    let stderr = "";
    try {
        const port = await new Promise<number>((resolve, reject) => {
            const onExit = (code: number | null, signal: string | null) => {
                reject(
                    new Error(
                        `dev-server exited before reporting a port (code=${code}, signal=${signal})\nstdout:\n${stdout}\nstderr:\n${stderr}`,
                    ),
                );
            };
            child.once("error", reject);
            child.once("exit", onExit);
            child.stdout.on("data", (chunk) => {
                stdout += chunk.toString();
                const match = stdout.match(/Scrybe browser port (?<port>\d+)/);
                if (match?.groups?.port) {
                    child.off("exit", onExit);
                    resolve(Number(match.groups.port));
                }
            });
            child.stderr.on("data", (chunk) => {
                stderr += chunk.toString();
            });
        });

        assert.ok(
            Number.isInteger(port) && port > 0,
            `expected valid TCP port, got ${port}`,
        );
    } finally {
        if (child.exitCode === null && child.signalCode === null) {
            const closed = new Promise<void>((resolve) => {
                child.once("exit", () => resolve());
            });
            child.kill();
            await closed;
        }
    }
}, 30000);
