import assert from "node:assert/strict";
import { test } from "vitest";
import {
    parseCliArgs,
    resolveBuildCommand,
    resolveLaunchBinary,
} from "../../scripts/run-force-update.mjs";

test("resolveBuildCommand maps platforms to tauri build bundles", () => {
    assert.deepEqual(resolveBuildCommand("darwin", "pnpm"), {
        command: "pnpm",
        args: ["tauri", "build", "--bundles", "app"],
    });
    assert.deepEqual(resolveBuildCommand("win32", "pnpm"), {
        command: "pnpm",
        args: ["tauri", "build", "--no-bundle"],
    });
    assert.deepEqual(resolveBuildCommand("linux", "pnpm"), {
        command: "pnpm",
        args: ["tauri", "build", "--bundles", "appimage"],
    });
});

test("resolveLaunchBinary locates Scrybe binary per platform", () => {
    assert.equal(
        resolveLaunchBinary("win32", "C:\\repo\\target"),
        "C:\\repo\\target\\release\\scrybe.exe",
    );
    assert.equal(
        resolveLaunchBinary("darwin", "/repo/target"),
        "/repo/target/release/bundle/macos/Scrybe.app/Contents/MacOS/scrybe",
    );
    assert.equal(
        resolveLaunchBinary("linux", "/repo/target", {
            existsSync: () => true,
            readdirSync: () => ["scrybe_0.2.16.AppImage"],
            statSync: () => ({ mtimeMs: 100 }),
        }),
        "/repo/target/release/bundle/appimage/scrybe_0.2.16.AppImage",
    );
});

test("parseCliArgs handles --pnpm, --no-build, and passthrough args", () => {
    assert.deepEqual(
        parseCliArgs(["--no-build", "--pnpm", "pnpm.cmd", "--", "--verbose"]),
        {
            pnpmCommand: "pnpm.cmd",
            skipBuild: true,
            extraArgs: ["--verbose"],
        },
    );
});
