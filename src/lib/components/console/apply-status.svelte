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
    let announcements = $state({ polite: "", error: "" });
    let lastAnnouncement = { polite: "", error: "" };
    let disposed = false;
    let announceToken = 0;

    function announce(
        channel: "polite" | "error",
        label: string,
        retrigger: boolean,
    ) {
        const other = channel === "error" ? "polite" : "error";
        announcements[other] = "";
        lastAnnouncement[other] = "";
        const token = ++announceToken;
        if (retrigger && lastAnnouncement[channel] === label) {
            announcements[channel] = "";
            queueMicrotask(() => {
                if (disposed || token !== announceToken) return;
                announcements[channel] = label;
                lastAnnouncement[channel] = label;
            });
        } else {
            announcements[channel] = label;
            lastAnnouncement[channel] = label;
        }
    }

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
        const { phase, label, confirmCycle, errorCycle } = controller;
        if (phase === "idle") {
            announcements = { polite: "", error: "" };
            lastAnnouncement = { polite: "", error: "" };
            return;
        }
        displayedPhase = phase;
        displayedLabel = label;
        if (phase === "error") {
            announce("error", label, errorCycle > 1);
        } else {
            announce("polite", label, phase === "applied" && confirmCycle > 1);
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
    {announcements.polite}
</span>
<span class="sr-only" role="alert" aria-live="assertive" aria-atomic="true">
    {announcements.error}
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
