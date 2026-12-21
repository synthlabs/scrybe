import assert from "node:assert/strict";
import {
    mkdirSync,
    mkdtempSync,
    realpathSync,
    rmSync,
    writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { createBuilder, createIdResolver, loadConfigFromFile } from "vite";
import { test } from "vitest";

function fixtureFile(path: string, contents = "") {
    mkdirSync(dirname(path), { recursive: true });
    writeFileSync(path, contents);
    return path;
}

function installSonner(root: string) {
    const dir = join(root, "node_modules/svelte-sonner");
    fixtureFile(
        join(dir, "package.json"),
        JSON.stringify({ name: "svelte-sonner", main: "index.js" }),
    );
    return fixtureFile(join(dir, "index.js"));
}

test("the app toaster and shared updater resolve the root Sonner instance", async () => {
    const root = mkdtempSync(join(tmpdir(), "scrybe-updater-"));
    try {
        const sonner = installSonner(root);
        installSonner(join(root, "utils"));
        const toaster = fixtureFile(
            join(root, "src/lib/components/ui/sonner/sonner.svelte"),
        );
        const updater = fixtureFile(
            join(root, "utils/js/updater/controller.svelte.ts"),
        );

        // Vitest has its own dedupe list. Exercise the app's build settings in isolation.
        const app = await loadConfigFromFile(
            { command: "build", mode: "production" },
            resolve("vite.config.js"),
        );
        assert.ok(app);
        const builder = await createBuilder({
            root,
            configFile: false,
            envDir: false,
            resolve: app.config.resolve,
        });
        const client = builder.environments.client;
        const resolveId = createIdResolver(client.config);
        for (const importer of [toaster, updater]) {
            const id = await resolveId(client, "svelte-sonner", importer);
            assert.ok(id, `Could not resolve svelte-sonner from ${importer}`);
            assert.equal(realpathSync.native(id), realpathSync.native(sonner));
        }
    } finally {
        rmSync(root, { recursive: true, force: true });
    }
}, 30000);
