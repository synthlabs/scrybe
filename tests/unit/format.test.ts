import assert from "node:assert/strict";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "vitest";
import { runPrettier, shouldFormat } from "../../scripts/format.mjs";

test("format includes Scrybe sources, docs and configuration", () => {
    for (const file of [
        "src/routes/(app)/+page.svelte",
        "src/lib/app.css",
        "tests/unit/format.test.ts",
        "scripts/format.mjs",
        "README.md",
        "tests/README.md",
        ".prettierrc",
        ".vscode/settings.json",
        "package.json",
        "vite.config.js",
        "project.inlang/settings.json",
        "messages/en.json",
        "src-tauri/tauri.conf.json",
        "src-tauri/capabilities/default.json",
    ])
        assert.ok(shouldFormat(file), file);
});

test("format excludes generated, third-party and release files", () => {
    for (const file of [
        "src/lib/bindings.ts",
        "src/lib/paraglide/messages.js",
        "src-tauri/gen/schemas/desktop.json",
        "utils/js/index.ts",
        "internal/frontend/index.ts",
        "target/report.json",
        "SUMRY.md",
        "archive/notes.SUMRY.md",
        "pnpm-lock.yaml",
        "tests/python/unit/test_script.py",
    ])
        assert.equal(shouldFormat(file), false, file);
});

test("format check is read-only and write is idempotent with spaced paths", () => {
    const dir = mkdtempSync(join(tmpdir(), "scrybe format-"));
    try {
        const path = join(dir, "sample file.json");
        const original = '{"example":1}';
        writeFileSync(path, original);
        assert.equal(runPrettier("--check", [path]), 1);
        assert.equal(readFileSync(path, "utf8"), original);
        assert.equal(runPrettier("--write", [path]), 0);
        const formatted = readFileSync(path, "utf8");
        assert.notEqual(formatted, original);
        assert.equal(runPrettier("--check", [path]), 0);
        assert.equal(runPrettier("--write", [path]), 0);
        assert.equal(readFileSync(path, "utf8"), formatted);
    } finally {
        rmSync(dir, { recursive: true, force: true });
    }
}, 15000);
