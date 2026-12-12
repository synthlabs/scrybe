import assert from "node:assert/strict";
import { test } from "vitest";
import type { UpdateErrorStage } from "$utils/updater";
import { type UpdaterMocks, useUpdater } from "../../support/unit/updater";

function updater(overrides: Partial<Pick<UpdaterMocks, "check">> = {}) {
    const errors: { error: unknown; stage: UpdateErrorStage }[] = [];
    const api = useUpdater({
        check:
            overrides.check ??
            (async () => ({
                version: "1.0",
                downloadAndInstall: async () => {
                    throw new Error("install failure");
                },
            })),
        openUrl: async () => {
            throw new Error("link failure");
        },
    });
    return {
        ...api,
        errors,
        onError: (error: unknown, stage: UpdateErrorStage) =>
            errors.push({ error, stage }),
    };
}

const releaseUrl = "https://example.test/releases";

test("updater callback owns installation errors and removes progress without a second toast or log", async () => {
    const h = updater();
    const controller = await h.checkForAppUpdates(releaseUrl, {
        onError: h.onError,
    });
    assert.ok(controller);
    await controller.triggerPrimaryAction();

    assert.deepEqual(
        h.errors.map(({ stage }) => stage),
        ["install"],
    );
    assert.deepEqual(h.toast.dismiss.mock.calls, [[controller.toastId]]);
    assert.deepEqual(
        h.toast.custom.mock.calls.map(([, options]) => options.id),
        [controller.toastId, controller.toastId],
    );
    assert.equal(h.logger.error.mock.calls.length, 0);
});

test("installation errors without a callback show an error toast and log the failure", async () => {
    const h = updater();
    const controller = await h.checkForAppUpdates(releaseUrl);
    assert.ok(controller);
    await controller.triggerPrimaryAction();

    assert.equal(controller.phase, "error");
    assert.equal(controller.statusText, "Update failed: install failure");
    assert.equal(h.toast.custom.mock.calls.at(-1)?.[1].duration, 6000);
    assert.equal(h.logger.error.mock.calls.length, 1);
});

test("update checking and external-link failures reach the callback", async () => {
    const failed = updater({
        check: async () => {
            throw new Error("offline");
        },
    });
    assert.equal(
        await failed.checkForAppUpdates(releaseUrl, {
            onError: failed.onError,
        }),
        null,
    );
    assert.equal(failed.errors[0]?.stage, "check");
    assert.equal(failed.toast.custom.mock.calls.length, 0);

    const external = updater();
    const controller = await external.checkForAppUpdates(releaseUrl, {
        onError: external.onError,
        updateAction: {
            kind: "external",
            label: "Package manager",
            url: "https://example.test/install",
        },
    });
    assert.ok(controller);
    await controller.triggerPrimaryAction();
    assert.equal(external.errors[0]?.stage, "external_update");
    assert.equal(external.logger.error.mock.calls.length, 0);
});

test("release-note failures during download reach the same callback", async () => {
    const download = Promise.withResolvers<void>();
    const h = updater({
        check: async () => ({
            version: "1.0",
            downloadAndInstall: () => download.promise,
        }),
    });
    const controller = await h.checkForAppUpdates(releaseUrl, {
        onError: h.onError,
    });
    assert.ok(controller);

    const installing = controller.triggerPrimaryAction();
    try {
        assert.equal(controller.phase, "downloading");
        await controller.openReleaseNotes();
        assert.deepEqual(
            h.errors.map(({ stage }) => stage),
            ["release_notes"],
        );
        assert.equal(h.logger.error.mock.calls.length, 0);
    } finally {
        download.resolve();
        await installing;
    }
});
