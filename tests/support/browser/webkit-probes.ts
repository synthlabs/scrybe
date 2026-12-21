import { inspectDisclosureMotion } from "./disclosure-motion";

export type MotionCase = {
    id: number;
    scope: string;
    locale: string;
    width: number;
    height: number;
    font: number;
    reduced: boolean;
};

async function waitFor<T>(
    check: () => T,
    message: string,
    timeout = 15000,
): Promise<NonNullable<T>> {
    const deadline = performance.now() + timeout;
    while (performance.now() < deadline) {
        const value = check();
        if (value) return value as NonNullable<T>;
        await new Promise((resolve) => setTimeout(resolve, 50));
    }
    throw new Error(message);
}

export async function inspectWebKitCase(options: MotionCase) {
    await waitFor(
        () => document.querySelector("#home-details-toggle"),
        "Home did not mount",
    );
    window.fixtureStates = await import("$lib/stores/state.svelte");
    for (const state of Object.values(window.fixtureStates)) state.ready = true;
    document.documentElement.style.fontSize = options.font + "px";
    window.fixtureStates.app_state.obj.home_right_rail.open = true;
    await new Promise((resolve) => setTimeout(resolve, 350));
    if (
        matchMedia("(prefers-reduced-motion: reduce)").matches !==
        options.reduced
    )
        throw new Error(
            "WebKit motion preference differs from the requested case",
        );
    const report = await inspectDisclosureMotion({
        reducedMotion: options.reduced,
    });
    return {
        id: options.id,
        options,
        viewport: [innerWidth, innerHeight],
        ...report,
    };
}
