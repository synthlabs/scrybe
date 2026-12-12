import type { ExternalToast } from "svelte-sonner";
import { vi } from "vitest";
import type {
    CheckForAppUpdatesOptions,
    UpdateHandle,
    UpdateToastController,
} from "$utils/updater";

type ToastOptions = ExternalToast & {
    componentProps: { controller: UpdateToastController };
};

const mocks = vi.hoisted(() => ({
    check: vi.fn(),
    openUrl: vi.fn(),
    relaunch: vi.fn(),
    toast: {
        custom: vi.fn<(component: unknown, options: ToastOptions) => void>(),
        dismiss: vi.fn<(id: string | number) => void>(),
    },
    logger: { info: vi.fn(), warn: vi.fn(), error: vi.fn() },
}));

vi.mock("@tauri-apps/plugin-updater", () => ({ check: mocks.check }));
vi.mock("@tauri-apps/plugin-opener", () => ({ openUrl: mocks.openUrl }));
vi.mock("@tauri-apps/plugin-process", () => ({ relaunch: mocks.relaunch }));
vi.mock("svelte-sonner", () => ({ toast: mocks.toast }));
vi.mock("$utils/log", () => ({ default: mocks.logger }));

import { checkForAppUpdates } from "$utils/updater";

export type UpdaterMocks = {
    check: () => Promise<UpdateHandle | null>;
    openUrl?: (url: string) => Promise<unknown>;
    relaunch?: () => Promise<unknown>;
};

export function useUpdater({
    check,
    openUrl = async () => {},
    relaunch = async () => {},
}: UpdaterMocks) {
    mocks.check.mockImplementation(check);
    mocks.openUrl.mockImplementation(openUrl);
    mocks.relaunch.mockImplementation(relaunch);

    return {
        checkForAppUpdates: (
            url: string,
            options?: CheckForAppUpdatesOptions,
        ) =>
            checkForAppUpdates(url, {
                countdownMs: 0,
                downloadBeatMs: 0,
                installBeatMs: 0,
                restartingBeatMs: 0,
                ...options,
            }),
        toast: mocks.toast,
        logger: mocks.logger,
    };
}
