<script lang="ts">
    import { onDestroy, untrack } from "svelte";
    import CircleAlert from "@lucide/svelte/icons/circle-alert";
    import LoaderCircle from "@lucide/svelte/icons/loader-circle";
    import {
        CheckTrace,
        IconMorph,
        IconMorphLayer,
        MorphSlot,
    } from "$utils/motion";
    import {
        ApplyStatusController,
        type ApplyStatusPhase,
        type ApplyStatusResult,
    } from "./apply-status-controller.svelte";

    interface Props {
        dirty: boolean;
        busy: boolean;
        hasError?: boolean;
        applySequence: number;
        result: ApplyStatusResult;
        dirtyLabel: string;
        workingLabel: string;
        appliedLabel: string;
        errorLabel: string;
        statusAttr?: "settings" | "overlay";
        class?: string;
    }

    let {
        dirty,
        busy,
        hasError = false,
        applySequence,
        result,
        dirtyLabel,
        workingLabel,
        appliedLabel,
        errorLabel,
        statusAttr = "settings",
        class: className = "",
    }: Props = $props();

    const controller = new ApplyStatusController();

    let displayedPhase = $state<Exclude<ApplyStatusPhase, "idle">>("applied");
    let displayedLabel = $state("");
    let politeAnnouncement = $state("");
    let errorAnnouncement = $state("");
    let lastPoliteAnnouncement = "";
    let lastErrorAnnouncement = "";
    let disposed = false;
    let announceToken = 0;

    $effect(() => {
        const snapshot = {
            dirty,
            busy,
            hasError,
            applySequence,
            result,
            dirtyLabel,
            workingLabel,
            appliedLabel,
            errorLabel,
        };
        untrack(() => controller.sync(snapshot));
    });

    $effect(() => {
        const phase = controller.phase;
        const label = controller.label;
        const confirmCycle = controller.confirmCycle;
        const errorCycle = controller.errorCycle;

        if (phase === "idle") {
            politeAnnouncement = "";
            errorAnnouncement = "";
            lastPoliteAnnouncement = "";
            lastErrorAnnouncement = "";
            return;
        }

        displayedPhase = phase;
        displayedLabel = label;

        if (phase === "error") {
            politeAnnouncement = "";
            lastPoliteAnnouncement = "";
            const token = ++announceToken;
            if (errorCycle > 1 && lastErrorAnnouncement === label) {
                errorAnnouncement = "";
                queueMicrotask(() => {
                    if (!disposed && token === announceToken) {
                        errorAnnouncement = label;
                        lastErrorAnnouncement = label;
                    }
                });
            } else {
                errorAnnouncement = label;
                lastErrorAnnouncement = label;
            }
            return;
        }

        errorAnnouncement = "";
        lastErrorAnnouncement = "";
        const token = ++announceToken;
        if (
            phase === "applied" &&
            confirmCycle > 1 &&
            lastPoliteAnnouncement === label
        ) {
            politeAnnouncement = "";
            queueMicrotask(() => {
                if (!disposed && token === announceToken) {
                    politeAnnouncement = label;
                    lastPoliteAnnouncement = label;
                }
            });
        } else {
            politeAnnouncement = label;
            lastPoliteAnnouncement = label;
        }
    });

    onDestroy(() => {
        disposed = true;
        announceToken += 1;
        controller.dispose();
    });

    let isDirty = $derived(displayedPhase === "dirty");
    let isWorking = $derived(displayedPhase === "working");
    let isApplied = $derived(displayedPhase === "applied");
    let isError = $derived(displayedPhase === "error");
</script>

<MorphSlot
    open={controller.open}
    class={className}
    data-apply-status-slot
    data-phase={controller.phase}
>
    <div
        class="inline-flex h-7 items-center gap-1.5 pr-1 text-xs leading-none font-medium whitespace-nowrap tabular-nums"
        data-settings-status={statusAttr === "settings" ? "" : undefined}
        data-overlay-status={statusAttr === "overlay" ? "" : undefined}
        data-apply-status
        data-phase={controller.phase}
        data-confirm-cycle={controller.confirmCycle}
    >
        <IconMorph class="size-3.5">
            <IconMorphLayer active={isDirty}>
                <span class="bg-status-warn size-1.5 rounded-full"></span>
            </IconMorphLayer>
            <IconMorphLayer active={isWorking} class="text-scrybe">
                <span class="apply-status-spinner inline-flex">
                    <LoaderCircle class="size-3.5" />
                </span>
            </IconMorphLayer>
            <IconMorphLayer active={isApplied} class="text-scrybe">
                {#if isApplied}
                    {#key controller.confirmCycle}
                        <CheckTrace
                            animate
                            strokeWidth={2.5}
                            class="size-3.5"
                        />
                    {/key}
                {/if}
            </IconMorphLayer>
            <IconMorphLayer active={isError} class="text-destructive">
                <CircleAlert class="size-3.5" />
            </IconMorphLayer>
        </IconMorph>
        <span
            class={isError
                ? "text-destructive"
                : isApplied
                  ? "text-foreground"
                  : "text-muted-foreground"}
            data-apply-status-label
        >
            {displayedLabel}
        </span>
    </div>
</MorphSlot>
<span class="sr-only" role="status" aria-live="polite" aria-atomic="true">
    {politeAnnouncement}
</span>
<span class="sr-only" role="alert" aria-live="assertive" aria-atomic="true">
    {errorAnnouncement}
</span>

<style>
    .apply-status-spinner {
        animation: scrybe-apply-spin 900ms linear infinite;
    }

    @keyframes scrybe-apply-spin {
        from {
            transform: rotate(0deg);
        }
        to {
            transform: rotate(360deg);
        }
    }

    @media (prefers-reduced-motion: reduce) {
        .apply-status-spinner {
            animation: none;
        }
    }
</style>
