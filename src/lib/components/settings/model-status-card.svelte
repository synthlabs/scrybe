<script lang="ts">
    import Check from "@lucide/svelte/icons/check";
    import CircleAlert from "@lucide/svelte/icons/circle-alert";
    import Folder from "@lucide/svelte/icons/folder";
    import LoaderCircle from "@lucide/svelte/icons/loader-circle";
    import { Button } from "$lib/components/ui/button/index.ts";
    import { IconMorph, IconMorphLayer } from "$utils/motion";
    import { m as msgs } from "$lib/paraglide/messages";
    import {
        formatMegabytes,
        type ModelCardState,
        type ModelMode,
    } from "$lib/settings/model-status";
    import type { ModelLanguage, SettingsErrorKind } from "$lib/bindings";

    interface Props {
        state: ModelCardState;
        mode: ModelMode;
        disabled: boolean;
        retryBlocked?: boolean;
        onChooseFolder: () => void;
        onRetry: () => void;
        onReportError: () => void;
    }

    let {
        state: card,
        mode,
        disabled,
        retryBlocked = false,
        onChooseFolder,
        onRetry,
        onReportError,
    }: Props = $props();

    function languageLabel(language: ModelLanguage): string {
        return language === "ru"
            ? msgs.settings_model_option_russian()
            : msgs.settings_model_option_english();
    }

    function applyErrorTitle(kind: SettingsErrorKind | null): string {
        if (kind === "download") return msgs.settings_error_download();
        if (kind === "model_load") return msgs.settings_error_model();
        return msgs.settings_model_unavailable_title();
    }

    const phase = $derived(
        card.kind === "progress"
            ? card.stage
            : card.kind === "pending_managed" || card.kind === "pending_custom"
              ? "pending"
              : card.kind === "custom_unselected"
                ? "empty"
                : card.kind,
    );

    const isReady = $derived(card.kind === "ready");
    const isPending = $derived(
        card.kind === "pending_managed" || card.kind === "pending_custom",
    );
    const isProgress = $derived(card.kind === "progress");
    const isError = $derived(card.kind === "error");
    const isEmpty = $derived(
        card.kind === "custom_unselected" || card.kind === "unconfigured",
    );

    const title = $derived.by(() => {
        switch (card.kind) {
            case "ready":
                return card.modelName || msgs.settings_no_model();
            case "pending_managed": {
                const language = languageLabel(card.language);
                return card.cached
                    ? msgs.settings_model_pending_cached_title({ language })
                    : msgs.settings_model_pending_download_title({ language });
            }
            case "pending_custom":
                return msgs.settings_model_pending_custom_title({
                    file: card.filename,
                });
            case "custom_unselected":
                return msgs.settings_model_custom_empty_title();
            case "unconfigured":
                return msgs.settings_no_model();
            case "error":
                return card.source === "apply"
                    ? applyErrorTitle(card.errorKind)
                    : msgs.settings_model_unavailable_title();
            case "progress": {
                if (card.stage === "checking") {
                    return card.language
                        ? msgs.settings_model_checking_language({
                              language: languageLabel(card.language),
                          })
                        : msgs.settings_model_checking();
                }
                if (card.stage === "downloading") {
                    if (card.modelName) {
                        return msgs.settings_model_downloading_named({
                            model: card.modelName,
                        });
                    }
                    return card.language
                        ? msgs.settings_model_downloading_language({
                              language: languageLabel(card.language),
                          })
                        : msgs.settings_downloading();
                }
                if (card.stage === "installing") {
                    return card.modelName
                        ? msgs.settings_model_installing_named({
                              model: card.modelName,
                          })
                        : msgs.settings_model_installing();
                }
                return card.modelName
                    ? msgs.settings_model_loading_named({
                          model: card.modelName,
                      })
                    : msgs.settings_loading_model();
            }
        }
    });

    const description = $derived.by(() => {
        switch (card.kind) {
            case "ready":
                return card.isCustom
                    ? msgs.settings_model_ready_custom_desc()
                    : "";
            case "pending_managed":
                return card.cached
                    ? msgs.settings_model_pending_cached_desc()
                    : msgs.settings_model_pending_download_desc();
            case "pending_custom":
                return msgs.settings_model_pending_custom_desc();
            case "custom_unselected":
                return msgs.settings_custom_choose_first();
            case "unconfigured":
                return msgs.settings_model_unconfigured_desc();
            case "error":
                return card.source === "apply"
                    ? msgs.settings_error_pending()
                    : msgs.settings_model_unavailable_desc();
            case "progress":
                if (card.stage === "checking")
                    return msgs.settings_model_checking_desc();
                if (card.stage === "installing")
                    return msgs.settings_model_installing_desc();
                if (card.stage === "loading")
                    return msgs.settings_model_loading_desc();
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

    const showChooseFolder = $derived(mode === "custom" && !isProgress);
</script>

<div
    class="border-border bg-background grid grid-cols-1 gap-2 rounded-md border p-3.5"
    role={isError ? "alert" : "status"}
    aria-live={isError ? "assertive" : "polite"}
    data-model-status
    data-model-phase={phase}
    data-settings-pending-model={isPending ? "" : undefined}
    data-settings-custom-hint={card.kind === "custom_unselected"
        ? ""
        : undefined}
    data-model-error={isError ? "" : undefined}
>
    <div class="flex flex-wrap items-center justify-between gap-x-3 gap-y-2">
        <div class="flex min-w-0 items-center gap-2.5">
            <IconMorph class="size-4 shrink-0">
                <IconMorphLayer active={isReady} class="text-scrybe">
                    <Check class="size-4" aria-hidden="true" />
                </IconMorphLayer>
                <IconMorphLayer active={isPending}>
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
                <IconMorphLayer active={isEmpty} class="text-muted-foreground">
                    <Folder class="size-4" aria-hidden="true" />
                </IconMorphLayer>
            </IconMorph>
            <p
                class={[
                    "min-w-0 text-sm leading-5 font-medium break-words",
                    isError ? "text-destructive" : "text-foreground",
                ]}
                data-settings-active-model={isReady ? "" : undefined}
            >
                {title}
            </p>
        </div>

        {#if card.kind === "ready" && card.version}
            <span
                class="text-muted-foreground font-mono text-xs tabular-nums"
                data-settings-active-model-version
            >
                {msgs.settings_model_version({ version: card.version })}
            </span>
        {:else if card.kind === "pending_managed" && card.cached}
            <span
                class="border-border bg-card text-muted-foreground rounded border px-1.5 py-0.5 text-xs font-medium"
                data-model-cached-badge
            >
                {msgs.settings_model_cached_badge()}
            </span>
        {:else if progressReadout}
            <span
                class="text-muted-foreground font-mono text-xs tabular-nums"
                data-model-progress-readout
            >
                {progressReadout}
            </span>
        {:else if showChooseFolder}
            <Button
                id="settings-choose-file"
                variant="outline"
                size="sm"
                class="max-w-full"
                {disabled}
                onclick={onChooseFolder}
            >
                <Folder class="size-4" aria-hidden="true" />
                {msgs.settings_model_choose_file()}
            </Button>
        {/if}
    </div>

    {#if card.kind === "progress"}
        <div
            class="model-progress-track bg-scrybe/15 relative h-1.5 w-full overflow-hidden rounded-full"
            role="progressbar"
            aria-label={title}
            aria-valuemin={0}
            aria-valuemax={100}
            aria-valuenow={card.indeterminate
                ? undefined
                : (card.percent ?? 0)}
            data-model-progress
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
                id="settings-retry-model"
                variant="outline"
                size="sm"
                disabled={disabled || retryBlocked}
                onclick={onRetry}
            >
                {msgs.settings_retry()}
            </Button>
            <Button variant="ghost" size="sm" onclick={onReportError}>
                {msgs.inbound_report()}
            </Button>
        </div>
    {/if}
</div>

<style>
    .model-status-spinner {
        animation: scrybe-model-spin 900ms linear infinite;
    }

    .model-progress-fill {
        transform-origin: left center;
        transform: scaleX(var(--model-progress, 0));
        transition: transform 180ms cubic-bezier(0.16, 1, 0.3, 1);
        will-change: transform;
    }

    .model-progress-track[data-indeterminate="true"] .model-progress-fill {
        animation: scrybe-model-indeterminate 1.4s
            cubic-bezier(0.16, 1, 0.3, 1) infinite;
    }

    @keyframes scrybe-model-spin {
        from {
            transform: rotate(0deg);
        }
        to {
            transform: rotate(360deg);
        }
    }

    @keyframes scrybe-model-indeterminate {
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
