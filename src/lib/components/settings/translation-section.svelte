<script lang="ts">
    import { Label } from "$lib/components/ui/label/index.ts";
    import { Panel } from "$lib/components/ui/panel/index.ts";
    import * as ToggleGroup from "$lib/components/ui/toggle-group/index.ts";
    import TranslationModelCard from "$lib/components/settings/translation-model-card.svelte";
    import type {
        TranslationConfig_Serialize as TranslationConfig,
        TranslationLanguage,
        TranslationOverlayMode,
        TranslationTimingMode,
    } from "$lib/bindings";
    import type { ModelMode } from "$lib/stores/settings-editor.svelte";
    import type { TranslationCardState } from "$lib/settings/translation-status";
    import { m as msgs } from "$lib/paraglide/messages";
    import Languages from "@lucide/svelte/icons/languages";

    let {
        value,
        asrMode,
        cardState,
        disabled = false,
        retryBlocked = false,
        onchange,
        onRetry,
        onReportError,
    }: {
        value: TranslationConfig;
        asrMode: ModelMode;
        cardState: TranslationCardState | null;
        disabled?: boolean;
        retryBlocked?: boolean;
        onchange: (next: TranslationConfig) => void;
        onRetry: () => void;
        onReportError: () => void;
    } = $props();

    const target_value = $derived(value.target_language ?? "off");
    const enabled = $derived(value.target_language !== null);

    const target_options: {
        value: "off" | TranslationLanguage;
        label: () => string;
    }[] = [
        { value: "off", label: msgs.settings_translation_off },
        { value: "eng", label: msgs.settings_translation_lang_eng },
        { value: "rus", label: msgs.settings_translation_lang_rus },
    ];

    const overlay_mode_options: {
        value: TranslationOverlayMode;
        label: () => string;
    }[] = [
        {
            value: "bilingual_stacked",
            label: msgs.settings_translation_overlay_bilingual,
        },
        {
            value: "translated_only",
            label: msgs.settings_translation_overlay_translated_only,
        },
    ];

    const timing_options: {
        value: TranslationTimingMode;
        label: () => string;
    }[] = [
        {
            value: "live_partials",
            label: msgs.settings_translation_timing_live,
        },
        {
            value: "finalized_only",
            label: msgs.settings_translation_timing_finalized,
        },
    ];

    const inferred_source = $derived(
        asrMode === "en" ? "eng" : asrMode === "ru" ? "rus" : null,
    );

    function sourceLanguageLabel(language: "eng" | "rus"): string {
        return language === "rus"
            ? msgs.settings_translation_lang_rus()
            : msgs.settings_translation_lang_eng();
    }

    function changeTarget(next: string) {
        if (next === "off") {
            onchange({ ...value, target_language: null });
        } else if (next === "eng" || next === "rus") {
            onchange({ ...value, target_language: next });
        }
    }

    function changeOverlayMode(next: string) {
        if (next === "bilingual_stacked" || next === "translated_only") {
            onchange({ ...value, overlay_mode: next });
        }
    }

    function changeTimingMode(next: string) {
        if (next === "live_partials" || next === "finalized_only") {
            onchange({ ...value, timing_mode: next });
        }
    }
</script>

<Panel
    id="settings-translation"
    aria-labelledby="settings-translation-heading"
    class="mb-7"
    data-settings-section="translation"
>
    <h2
        id="settings-translation-heading"
        class="mb-4 flex items-center gap-2 text-base font-semibold"
    >
        <Languages
            class="text-muted-foreground size-5 shrink-0"
            aria-hidden="true"
        />
        {msgs.settings_translation_heading()}
    </h2>

    <div class="grid grid-cols-1 gap-5">
        <p class="text-muted-foreground text-sm leading-5">
            {msgs.settings_translation_desc()}
        </p>

        <div
            class="grid grid-cols-1 gap-3"
            data-settings-control="translation-target"
        >
            <Label>{msgs.settings_translation_target_label()}</Label>
            <ToggleGroup.Root
                type="single"
                value={target_value}
                onValueChange={changeTarget}
                {disabled}
                aria-label={msgs.settings_translation_target_label()}
                class="h-auto w-fit max-w-full flex-wrap"
            >
                {#each target_options as option (option.value)}
                    <ToggleGroup.Item
                        id={`settings-translation-target-${option.value}`}
                        value={option.value}
                        class="h-auto px-3 py-1.5 text-sm"
                    >
                        {option.label()}
                    </ToggleGroup.Item>
                {/each}
            </ToggleGroup.Root>
            <p class="text-muted-foreground text-sm leading-5">
                {inferred_source
                    ? msgs.settings_translation_source_managed({
                          language: sourceLanguageLabel(inferred_source),
                      })
                    : msgs.settings_translation_source_auto()}
            </p>
            {#if cardState}
                <TranslationModelCard
                    state={cardState}
                    {disabled}
                    {retryBlocked}
                    {onRetry}
                    {onReportError}
                />
            {/if}
        </div>

        {#if enabled}
            <div
                class="grid grid-cols-1 gap-2.5"
                data-settings-control="translation-overlay-mode"
            >
                <Label>{msgs.settings_translation_overlay_mode_label()}</Label>
                <ToggleGroup.Root
                    type="single"
                    value={value.overlay_mode}
                    onValueChange={changeOverlayMode}
                    {disabled}
                    aria-label={msgs.settings_translation_overlay_mode_label()}
                    class="h-auto w-fit max-w-full flex-wrap"
                >
                    {#each overlay_mode_options as option (option.value)}
                        <ToggleGroup.Item
                            id={`settings-translation-overlay-${option.value}`}
                            value={option.value}
                            class="h-auto px-3 py-1.5 text-sm"
                        >
                            {option.label()}
                        </ToggleGroup.Item>
                    {/each}
                </ToggleGroup.Root>
                <p class="text-muted-foreground text-sm leading-5">
                    {msgs.settings_translation_overlay_mode_desc()}
                </p>
            </div>

            <div
                class="grid grid-cols-1 gap-2.5"
                data-settings-control="translation-timing"
            >
                <Label>{msgs.settings_translation_timing_label()}</Label>
                <ToggleGroup.Root
                    type="single"
                    value={value.timing_mode}
                    onValueChange={changeTimingMode}
                    {disabled}
                    aria-label={msgs.settings_translation_timing_label()}
                    class="h-auto w-fit max-w-full flex-wrap"
                >
                    {#each timing_options as option (option.value)}
                        <ToggleGroup.Item
                            id={`settings-translation-timing-${option.value}`}
                            value={option.value}
                            class="h-auto px-3 py-1.5 text-sm"
                        >
                            {option.label()}
                        </ToggleGroup.Item>
                    {/each}
                </ToggleGroup.Root>
                <p class="text-muted-foreground text-sm leading-5">
                    {msgs.settings_translation_timing_desc()}
                </p>
            </div>
        {/if}
    </div>
</Panel>
