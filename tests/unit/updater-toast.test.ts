import assert from "node:assert/strict";
import type { DownloadEvent } from "@tauri-apps/plugin-updater";
import { test } from "vitest";
import { runtimeImports } from "../support/unit/imports";
import { useUpdater } from "../support/unit/updater";

const releaseUrl = "https://example.test/releases";

test("no update shows no toast", async () => {
    const { checkForAppUpdates, toast } = useUpdater({
        check: async () => null,
    });

    assert.equal(await checkForAppUpdates(releaseUrl), null);
    assert.equal(toast.custom.mock.calls.length, 0);
});

test("release notes and installation progress retain their actions", async () => {
    const download = Promise.withResolvers<void>();
    const openedUrls: string[] = [];
    let sendDownloadEvent: ((event: DownloadEvent) => void) | undefined;
    let relaunched = false;
    const { checkForAppUpdates, toast } = useUpdater({
        check: async () => ({
            version: "1.2.3",
            downloadAndInstall(onEvent) {
                sendDownloadEvent = onEvent;
                return download.promise;
            },
        }),
        openUrl: async (url) => openedUrls.push(url),
        relaunch: async () => {
            relaunched = true;
        },
    });

    const controller = await checkForAppUpdates(releaseUrl);
    assert.ok(controller);
    assert.equal(controller.statusText, "Update 1.2.3 available");
    assert.equal(
        toast.custom.mock.calls[0]?.[1].componentProps.controller,
        controller,
    );

    const installing = controller.triggerPrimaryAction();
    assert.ok(sendDownloadEvent);
    assert.equal(controller.phase, "downloading");
    assert.equal(controller.showReleaseNotes, true);
    assert.equal(toast.custom.mock.calls.at(-1)?.[1].duration, Infinity);

    sendDownloadEvent({ event: "Started", data: { contentLength: 100 } });
    assert.equal(controller.downloadPercent, null);
    sendDownloadEvent({ event: "Progress", data: { chunkLength: 25 } });
    assert.equal(controller.downloadPercent, 25);
    sendDownloadEvent({ event: "Progress", data: { chunkLength: 25 } });
    assert.equal(controller.downloadPercent, 50);
    assert.deepEqual(openedUrls, []);
    await controller.openReleaseNotes();
    assert.deepEqual(openedUrls, [releaseUrl]);

    sendDownloadEvent({ event: "Finished" });
    assert.equal(controller.phase, "installing");
    assert.equal(controller.downloadPercent, 100);
    download.resolve();
    await installing;
    assert.equal(controller.phase, "restarting");
    assert.equal(relaunched, true);
});

test("installation failures show the error toast", async () => {
    const { checkForAppUpdates, toast } = useUpdater({
        check: async () => ({
            version: "1.2.3",
            async downloadAndInstall() {
                throw new Error("network unavailable");
            },
        }),
    });

    const controller = await checkForAppUpdates(releaseUrl);
    assert.ok(controller);
    await controller.triggerPrimaryAction();

    assert.equal(controller.phase, "error");
    assert.equal(controller.statusText, "Update failed: network unavailable");
    assert.equal(toast.custom.mock.calls.at(-1)?.[1].duration, 6000);
    assert.equal(
        toast.custom.mock.calls.at(-1)?.[1].componentProps.controller,
        controller,
    );
});

test("package manager actions open instructions without installing or restarting", async () => {
    const openedUrls: string[] = [];
    const { checkForAppUpdates, toast } = useUpdater({
        check: async () => ({
            version: "1.2.3",
            downloadAndInstall() {
                assert.fail("Package-manager updates must not install in-app");
            },
        }),
        openUrl: async (url) => openedUrls.push(url),
        relaunch: async () => assert.fail("External updates must not restart"),
    });
    const url = "https://github.com/synthlabs/scrybe#arch-linux-and-cachyos";

    const controller = await checkForAppUpdates(releaseUrl, {
        updateAction: {
            kind: "external",
            label: "Update via package manager",
            url,
        },
    });

    assert.ok(controller);
    assert.equal(controller.primaryActionLabel, "Update via package manager");
    await controller.triggerPrimaryAction();
    assert.deepEqual(openedUrls, [url]);
    assert.equal(toast.custom.mock.calls.length, 1);
});

test("updater controller loads the expected runtime modules", () => {
    assert.deepEqual(runtimeImports("utils/js/updater/controller.svelte.ts"), [
        "@tauri-apps/plugin-updater",
        "@tauri-apps/plugin-opener",
        "@tauri-apps/plugin-process",
        "svelte-sonner",
        "../log",
        "../motion/beats",
        "./UpdateToast.svelte",
    ]);
});
