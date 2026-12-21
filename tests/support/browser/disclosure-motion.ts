export async function inspectDisclosureMotion({ reducedMotion = false } = {}) {
    const errors: string[] = [];
    const transitions = [];
    const check = (condition: unknown, message: string) => {
        if (!condition) errors.push(message);
    };
    const pause = (ms: number) =>
        new Promise((resolve) => setTimeout(resolve, ms));
    const frame = () => new Promise<number>(requestAnimationFrame);
    const triggers = [
        ...document.querySelectorAll<HTMLElement>(
            "#home-details [data-collapsible-trigger]",
        ),
    ];
    check(triggers.length === 2, "home: both disclosure triggers exist");
    const snapshot = (trigger: HTMLElement) => {
        const content = document.getElementById(
            trigger.getAttribute("aria-controls")!,
        )!;
        const style = getComputedStyle(content);
        const chevron = getComputedStyle(
            trigger.querySelector("[data-disclosure-chevron]")!,
        );
        return {
            height: content.getBoundingClientRect().height,
            natural: content.scrollHeight,
            hidden: content.hidden,
            expanded: trigger.getAttribute("aria-expanded"),
            duration: parseFloat(style.animationDuration) * 1000,
            easing: style.animationTimingFunction,
            chevronDuration: parseFloat(chevron.transitionDuration) * 1000,
            chevronEasing: chevron.transitionTimingFunction,
            opacity: +style.opacity,
        };
    };
    type DisclosureFrame = ReturnType<typeof snapshot> & { ms?: number };
    const record = async (trigger: HTMLElement, action: () => void) => {
        const frames: DisclosureFrame[] = [snapshot(trigger)];
        action();
        const start = performance.now();
        do {
            await frame();
            frames.push({
                ...snapshot(trigger),
                ms: performance.now() - start,
            });
        } while (performance.now() - start < 400);
        return frames;
    };
    const intermediate = (frames: DisclosureFrame[]) => {
        const start = frames[0].height,
            end = frames.at(-1)!.height;
        return frames.some(
            (item) =>
                item.height > Math.min(start, end) + 1 &&
                item.height < Math.max(start, end) - 1,
        );
    };
    for (const [index, trigger] of triggers.entries()) {
        if (trigger.getAttribute("aria-expanded") === "true") trigger.click();
        await pause(350);
        for (const open of [true, false, true, false]) {
            trigger.focus({ preventScroll: true });
            const frames = await record(trigger, () =>
                trigger.dispatchEvent(
                    new KeyboardEvent("keydown", {
                        key: open ? "Enter" : " ",
                        bubbles: true,
                        cancelable: true,
                    }),
                ),
            );
            const label = `home/${index}/${open ? "open" : "close"}`;
            transitions.push({ label, frames });
            const start = frames[0],
                end = frames.at(-1)!;
            check(
                end.expanded === String(open) && end.hidden === !open,
                `${label}: final disclosure state`,
            );
            check(
                document.activeElement === trigger,
                `${label}: trigger retains keyboard focus`,
            );
            check(
                Math.abs(end.duration - (reducedMotion ? 0.01 : 150)) < 0.001,
                `${label}: shared duration`,
            );
            check(
                end.chevronDuration === end.duration &&
                    end.chevronEasing === end.easing,
                `${label}: matching chevron motion`,
            );
            check(
                end.easing === "cubic-bezier(0, 0, 0.2, 1)",
                `${label}: ease-out`,
            );
            check(
                frames.every((item) => item.opacity === 1),
                `${label}: content stays opaque`,
            );
            check(
                intermediate(frames) ===
                    (!reducedMotion && Math.abs(start.height - end.height) > 2),
                `${label}: intermediate section heights`,
            );
            check(
                open
                    ? Math.abs(end.height - end.natural) <= 1
                    : end.height === 0,
                `${label}: natural final section height`,
            );
            if (!open) {
                const content = document.getElementById(
                    trigger.getAttribute("aria-controls")!,
                );
                content!
                    .querySelector<HTMLElement>("button, input, [tabindex='0']")
                    ?.focus({ preventScroll: true });
                check(
                    !content!.contains(document.activeElement),
                    `${label}: hidden controls cannot receive focus`,
                );
                trigger.focus({ preventScroll: true });
            }
        }
    }
    return { scope: "home", reducedMotion, errors, transitions };
}
