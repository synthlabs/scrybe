<script lang="ts">
    import Check from "@lucide/svelte/icons/check";
    import CircleAlert from "@lucide/svelte/icons/circle-alert";
    import LoaderCircle from "@lucide/svelte/icons/loader-circle";
    import { Button } from "$lib/components/ui/button/index.ts";
    import { IconMorph, IconMorphLayer } from "$utils/motion";
    import { m as msgs } from "$lib/paraglide/messages";
    import { formatMegabytes } from "$lib/settings/model-status";
    import type {
        TranslationCardState,
        TranslationPair,
    } from "$lib/settings/translation-status";
    import type { TranslationLanguage } from "$lib/bindings";

    interface Props {
        state: TranslationCardState;
        disabled: boolean;
        retryBlocked?: boolean;
        onRetry: () => void;
        onReportError: () => void;
    }

    let {
        state: card,
        disabled,
        retryBlocked = false,
        onRetry,
        onReportError,
    }: Props = $props();

    function languageLabel(language: TranslationLanguage): string {
        return language === "rus"
            ? msgs.settings_translation_lang_rus()
            : msgs.settings_translation_lang_eng();
    }

    function pairLabel(pair: TranslationPair): string {
        return `${languageLabel(pair.source)} → ${languageLabel(pair.target)}`;
    }

    const phase = $derived(card.kind === "progress" ? card.stage : card.kind);

    const isReady = $derived(card.kind === "ready");
    const isWarn = $derived(
        card.kind === "pending" ||
            card.kind === "same_language" ||
            card.kind === "paused",
    );
    const isProgress = $derived(card.kind === "progress");
    const isError = $derived(card.kind === "error" || card.kind === "missing");

    const title = $derived.by(() => {
        switch (card.kind) {
            case "ready":
                return pairLabel(card.pair);
            case "pending": {
                const pair = pairLabel(card.pair);
                return card.cached
                    ? msgs.settings_translation_pending_cached_title({ pair })
                    : msgs.settings_translation_pending_download_title({
                          pair,
                      });
            }
            case "same_language":
                return msgs.settings_translation_same_language_title();
            case "paused":
                return msgs.settings_translation_paused_title();
            case "missing":
                return msgs.settings_translation_missing_title({
                    pair: pairLabel(card.pair),
                });
            case "error":
                return card.source === "apply"
                    ? msgs.settings_error_translation_download()
                    : msgs.settings_translation_unavailable_title();
            case "progress": {
                const pair = pairLabel(card.pair);
                if (card.stage === "checking") {
                    return msgs.settings_translation_checking_pair({ pair });
                }
                if (card.stage === "downloading") {
                    return msgs.settings_translation_downloading_pair({ pair });
                }
                return msgs.settings_translation_installing_pair({ pair });
            }
        }
    });

    const description = $derived.by(() => {
        switch (card.kind) {
            case "ready":
                return "";
            case "pending":
                return card.cached
                    ? msgs.settings_translation_pending_cached_desc()
                    : msgs.settings_translation_pending_download_desc();
            case "same_language":
                return msgs.settings_translation_same_language_desc();
            case "paused":
                return msgs.settings_translation_paused_desc();
            case "missing":
                return msgs.settings_translation_missing_desc();
            case "error":
                return card.source === "apply"
                    ? msgs.settings_error_pending()
                    : msgs.settings_translation_unavailable_desc();
            case "progress":
                if (card.stage === "checking")
                    return msgs.settings_model_checking_desc();
                if (card.stage === "installing")
                    return msgs.settings_model_installing_desc();
                return "";
        }
    });

    const progressReadout = $derived.by(() => {
        if (card.kind !== "progress") return "";
        if (card.stage === "downloading" && card.percent !== null) {
            return msgs.settings_model_download_bytes({
                percent: card.percent,
                downloaded: formatMegabytes(card.downloadedBytes),
                total: formatMegabytes(card.totalBytes),
            });
        }
        if (card.stage === "installing" && card.percent !== null) {
            return msgs.settings_model_download_percent({
                percent: card.percent,
            });
        }
        return "";
    });

    const progressRatio = $derived.by(() => {
        if (card.kind !== "progress") return 0;
        if (card.indeterminate || card.percent === null) return 0.35;
        return card.percent / 100;
    });
</script>

<div
    class="border-border bg-background grid grid-cols-1 gap-2 rounded-md border p-3.5"
    role={isError ? "alert" : "status"}
    aria-live={isError ? "assertive" : "polite"}
    data-translation-model-status
    data-translation-model-phase={phase}
    data-translation-pending-model={card.kind === "pending" ? "" : undefined}
    data-translation-same-language={card.kind === "same_language"
        ? ""
        : undefined}
    data-translation-model-error={isError ? "" : undefined}
>
    <div class="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
        <div class="flex min-w-0 items-center gap-2.5">
            <IconMorph class="size-4 shrink-0">
                <IconMorphLayer active={isReady} class="text-scrybe">
                    <Check class="size-4" aria-hidden="true" />
                </IconMorphLayer>
                <IconMorphLayer active={isWarn}>
                    <span
                        class="bg-status-warn inline-block size-2 rounded-full"
                        aria-hidden="true"
                    ></span>
                </IconMorphLayer>
                <IconMorphLayer active={isProgress} class="text-scrybe">
                    <span class="model-status-spinner inline-flex">
                        <LoaderCircle class="size-4" aria-hidden="true" />
                    </span>
                </IconMorphLayer>
                <IconMorphLayer active={isError} class="text-destructive">
                    <CircleAlert class="size-4" aria-hidden="true" />
                </IconMorphLayer>
            </IconMorph>
            <p
                class={[
                    "min-w-0 text-sm leading-5 font-medium break-words",
                    isError ? "text-destructive" : "text-foreground",
                ]}
                data-translation-active-model={isReady ? "" : undefined}
            >
                {title}
            </p>
        </div>

        {#if card.kind === "ready" && card.version}
            <span
                class="text-muted-foreground font-mono text-xs tabular-nums"
                data-translation-active-model-version
            >
                {msgs.settings_model_version({ version: card.version })}
            </span>
        {:else if card.kind === "pending" && card.cached}
            <span
                class="border-border bg-card text-muted-foreground rounded border px-1.5 py-0.5 text-xs font-medium"
                data-translation-cached-badge
            >
                {msgs.settings_model_cached_badge()}
            </span>
        {:else if progressReadout}
            <span
                class="text-muted-foreground font-mono text-xs tabular-nums"
                data-translation-progress-readout
            >
                {progressReadout}
            </span>
        {/if}
    </div>

    {#if card.kind === "progress"}
        <div
            class="model-progress-track bg-scrybe/15 relative h-1.5 w-full overflow-hidden rounded-full"
            role="progressbar"
            aria-label={title}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={card.indeterminate ? undefined : (card.percent ?? 0)}
            data-translation-model-progress
            data-stage={card.stage}
            data-indeterminate={card.indeterminate ? "true" : "false"}
        >
            <div
                class="model-progress-fill bg-scrybe h-full w-full rounded-full"
                style:--model-progress={progressRatio}
            ></div>
        </div>
    {/if}

    {#if description}
        <p class="text-muted-foreground text-sm leading-5">
            {description}
        </p>
    {/if}

    {#if card.kind === "error"}
        {#if card.details}
            <details class="text-muted-foreground text-xs">
                <summary
                    class="focus-visible:outline-scrybe w-fit cursor-pointer rounded-md py-1 focus-visible:outline-2"
                >
                    {msgs.settings_technical_details()}
                </summary>
                <pre
                    class="mt-2 max-h-32 overflow-auto font-mono leading-5 break-words whitespace-pre-wrap">{card.details}</pre>
            </details>
        {/if}
        <div class="flex flex-wrap items-center gap-2 pt-1">
            <Button
                id="settings-retry-translation-model"
                variant="outline"
                size="sm"
                disabled={disabled || (card.source === "apply" && retryBlocked)}
                onclick={onRetry}
            >
                {msgs.settings_retry()}
            </Button>
            <Button variant="ghost" size="sm" onclick={onReportError}>
                {msgs.inbound_report()}
            </Button>
        </div>
    {:else if card.kind === "missing"}
        <div class="flex flex-wrap items-center gap-2 pt-1">
            <Button
                id="settings-retry-translation-model"
                variant="outline"
                size="sm"
                {disabled}
                onclick={onRetry}
            >
                {msgs.settings_translation_download_action()}
            </Button>
        </div>
    {/if}
</div>

<style>
    .model-status-spinner {
        animation: scrybe-translation-spin 900ms linear infinite;
    }

    .model-progress-fill {
        transform-origin: left center;
        transform: scaleX(var(--model-progress, 0));
        transition: transform 180ms cubic-bezier(0.16, 1, 0.3, 1);
        will-change: transform;
    }

    .model-progress-track[data-indeterminate="true"] .model-progress-fill {
        animation: scrybe-translation-indeterminate 1.4s
            cubic-bezier(0.16, 1, 0.3, 1) infinite;
    }

    @keyframes scrybe-translation-spin {
        from {
            transform: rotate(0deg);
        }
        to {
            transform: rotate(360deg);
        }
    }

    @keyframes scrybe-translation-indeterminate {
        0% {
            transform: translateX(-100%) scaleX(0.35);
        }
        100% {
            transform: translateX(300%) scaleX(0.35);
        }
    }

    @media (prefers-reduced-motion: reduce) {
        .model-status-spinner,
        .model-progress-track[data-indeterminate="true"] .model-progress-fill {
            animation: none;
        }

        .model-progress-fill {
            transition: none;
        }
    }
</style>
