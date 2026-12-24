<script lang="ts">
    import { onMount, untrack } from "svelte";
    import { open } from "@tauri-apps/plugin-dialog";
    import { captureInlineError, openErrorReport } from "$lib/errors";
    import {
        errorDetails,
        type ErrorIncident,
    } from "$utils/inbound/controller";
    import { Button } from "$lib/components/ui/button/index.ts";
    import { Input } from "$lib/components/ui/input/index.ts";
    import { Label } from "$lib/components/ui/label/index.ts";
    import { Slider } from "$lib/components/ui/slider/index.ts";
    import * as Select from "$lib/components/ui/select/index.ts";
    import * as ToggleGroup from "$lib/components/ui/toggle-group/index.ts";
    import * as Tooltip from "$lib/components/ui/tooltip/index.ts";
    import Disclosure from "$lib/components/overlay/disclosure.svelte";
    import ToggleField from "$lib/components/settings/toggle-field.svelte";
    import ModelStatusCard from "$lib/components/settings/model-status-card.svelte";
    import TranslationSection from "$lib/components/settings/translation-section.svelte";
    import ApplyStatus from "$lib/components/console/apply-status.svelte";
    import { CheckTrace, IconMorph, IconMorphLayer } from "$utils/motion";
    import { Panel } from "$lib/components/ui/panel/index.ts";
    import Mic from "@lucide/svelte/icons/mic";
    import Brain from "@lucide/svelte/icons/brain";
    import LifeBuoy from "@lucide/svelte/icons/life-buoy";
    import {
        commands,
        type AudioDeviceOption_Serialize as AudioDeviceOption,
        type AudioError,
        type SettingsErrorKind,
    } from "$lib/bindings";
    import { groupAudioDevices, savedAudioDevice } from "$lib/audio-devices";
    import { app_state, internal_state } from "$lib/stores/state.svelte";
    import {
        modelSourceMode,
        settings_editor as editor,
        type ModelMode,
    } from "$lib/stores/settings-editor.svelte";
    import {
        SEGMENTATION_PRESETS,
        matchingSegmentationPreset,
        matchesSettings,
        modelFilename,
        settingsValues,
        type SegmentationPresetId,
    } from "$lib/settings/values.js";
    import { deriveModelCardState } from "$lib/settings/model-status";
    import { deriveTranslationCardState } from "$lib/settings/translation-status";
    import { showActionError } from "$lib/home-errors";
    import { m as msgs } from "$lib/paraglide/messages";
    import Search from "@lucide/svelte/icons/search";
    import X from "@lucide/svelte/icons/x";
    import Copy from "@lucide/svelte/icons/copy";
    import LoaderCircle from "@lucide/svelte/icons/loader-circle";
    import RotateCcw from "@lucide/svelte/icons/rotate-ccw";

    let search = $state("");
    let devices: AudioDeviceOption[] = $state([]);
    let devices_loading = $state(true);
    let device_error: AudioError | null = $state(null);
    let devices_request: Promise<void> | null = null;
    let disposed = false;
    const device_groups = $derived(groupAudioDevices(devices));
    let device_report: ErrorIncident | null = $state(null);
    let copied = $state(false);
    let footer_height = $state(0);
    let window_height = $state(0);
    let copy_timer: ReturnType<typeof setTimeout>;
    const values = $derived(editor.values);
    const disabled = $derived(!app_state.ready || editor.busy);
    const searching = $derived(Boolean(search.trim()));
    const active_mode = $derived(editor.model_mode);
    const saved_mode = $derived(modelSourceMode(app_state.obj.model_source));
    const runtime = $derived(internal_state.obj.asr_runtime);
    const displayed_path = $derived(
        editor.model?.kind === "custom"
            ? editor.model.path
            : saved_mode === "custom"
              ? app_state.obj.model_path
              : "",
    );
    const model_card_state = $derived(
        deriveModelCardState({
            activeMode: active_mode,
            savedMode: saved_mode,
            draftModel: editor.model,
            savedModelPath: app_state.obj.model_path,
            runtime,
            activeProgress: editor.model_progress,
            cachedLanguages: editor.cached_languages,
            applyError: editor.error,
        }),
    );
    const translation_card_state = $derived(
        deriveTranslationCardState({
            activeAsrMode: active_mode,
            savedAsrMode: saved_mode,
            draftTarget: values.translation.target_language,
            savedTarget: app_state.obj.translation.target_language,
            runtime: internal_state.obj.translation_runtime,
            activeProgress: editor.translation_progress,
            cachedModels: editor.cached_translation_models,
            applyError: editor.error,
        }),
    );
    const missing_device = $derived(
        !devices_loading &&
            !device_error &&
            Boolean(values.current_device.id) &&
            !devices.some((device) => device.id === values.current_device.id),
    );
    const selected_device = $derived(
        devices.find((device) => device.id === values.current_device.id),
    );
    const device_label = $derived(
        selected_device
            ? optionLabel(selected_device)
            : values.current_device.id
              ? values.current_device.name
              : msgs.audio_device_default(),
    );
    const unsupported_device = $derived(
        missing_device && values.current_device.id.startsWith("alsa:"),
    );
    function optionLabel(device: AudioDeviceOption) {
        if (!device.is_default) return device.name;
        if (!device.kind) return msgs.audio_device_default();
        const name = device.name || msgs.audio_source_unavailable();
        return device.kind === "input"
            ? msgs.audio_default_input({ device: name })
            : msgs.audio_default_output({ device: name });
    }
    const custom_model_label = $derived(
        saved_mode === "custom" && app_state.obj.model_path
            ? modelFilename(app_state.obj.model_path)
            : msgs.settings_no_model(),
    );
    const managed_model_label = $derived(
        runtime.status === "ready" && runtime.model_name
            ? runtime.model_name
            : runtime.status === "downloading"
              ? msgs.settings_downloading()
              : runtime.status === "loading"
                ? msgs.settings_loading_model()
                : msgs.settings_no_model(),
    );
    const model_options: { value: ModelMode; label: () => string }[] = [
        { value: "en", label: msgs.settings_model_option_english },
        { value: "ru", label: msgs.settings_model_option_russian },
        { value: "custom", label: msgs.settings_model_option_custom },
    ];
    const segmentation_preset_options: {
        value: SegmentationPresetId;
        label: () => string;
    }[] = [
        {
            value: "responsive",
            label: msgs.settings_segmentation_preset_responsive,
        },
        {
            value: "balanced",
            label: msgs.settings_segmentation_preset_balanced,
        },
        {
            value: "relaxed",
            label: msgs.settings_segmentation_preset_relaxed,
        },
    ];
    const active_segmentation_preset = $derived(
        matchingSegmentationPreset(values.segmentation),
    );
    const pause_seconds_label = $derived(
        (values.segmentation.pause_ms / 1000).toFixed(1),
    );
    const error_messages: Record<SettingsErrorKind, () => string> = {
        busy: msgs.settings_error_busy,
        model_busy: msgs.settings_error_model_busy,
        running: msgs.settings_stop_first,
        invalid_device: msgs.settings_error_device,
        invalid_value: msgs.settings_error_value,
        download: msgs.settings_error_download,
        translation_download: msgs.settings_error_translation_download,
        model_load: msgs.settings_error_model,
        save: msgs.settings_error_save,
        internal: msgs.settings_error_save,
    };
    const match = (...terms: string[]) => matchesSettings(search, ...terms);
    const audio_match = $derived(
        match(
            msgs.settings_audio_heading(),
            msgs.audio_device_label(),
            msgs.settings_source_desc(),
            device_label,
            msgs.audio_group_inputs(),
            msgs.audio_group_outputs(),
            "audio input output playback source microphone current_device",
        ),
    );
    const preset_match = $derived(
        match(
            msgs.settings_audio_heading(),
            msgs.settings_segmentation_heading(),
            msgs.settings_segmentation_desc(),
            msgs.settings_segmentation_preset_responsive(),
            msgs.settings_segmentation_preset_balanced(),
            msgs.settings_segmentation_preset_relaxed(),
            "segmentation preset breaks",
        ),
    );
    const sentence_match = $derived(
        match(
            msgs.settings_audio_heading(),
            msgs.settings_break_on_sentences(),
            msgs.settings_break_on_sentences_desc(),
            "break_on_sentences sentence punctuation",
        ),
    );
    const pause_match = $derived(
        match(
            msgs.settings_audio_heading(),
            msgs.settings_pause_break_delay(),
            msgs.settings_pause_break_delay_desc(),
            "pause_ms pause silence",
        ),
    );
    const max_duration_match = $derived(
        match(
            msgs.settings_audio_heading(),
            msgs.settings_max_segment_duration(),
            msgs.settings_max_segment_duration_desc(),
            "max_segment_s duration buffer",
        ),
    );
    const max_words_match = $derived(
        match(
            msgs.settings_audio_heading(),
            msgs.settings_max_segment_words(),
            msgs.settings_max_segment_words_desc(),
            "max_segment_words words",
        ),
    );
    const advanced_segment_match = $derived(
        sentence_match || pause_match || max_duration_match || max_words_match,
    );
    const model_match = $derived(
        match(
            msgs.settings_model_heading(),
            msgs.settings_model_desc(),
            msgs.settings_model_option_english(),
            msgs.settings_model_option_russian(),
            msgs.settings_model_option_custom(),
            msgs.settings_model_managed_desc(),
            msgs.settings_model_choose_file(),
            msgs.settings_model_path_label(),
            msgs.settings_custom_model(),
            custom_model_label,
            managed_model_label,
            runtime.model_version,
            displayed_path,
            "model model_source model_path english russian custom sherpa onnx directory folder pack",
        ),
    );
    const translation_match = $derived(
        match(
            msgs.settings_translation_heading(),
            msgs.settings_translation_desc(),
            msgs.settings_translation_target_label(),
            msgs.settings_translation_off(),
            msgs.settings_translation_lang_eng(),
            msgs.settings_translation_lang_rus(),
            msgs.settings_translation_overlay_mode_label(),
            msgs.settings_translation_overlay_bilingual(),
            msgs.settings_translation_overlay_translated_only(),
            msgs.settings_translation_timing_label(),
            msgs.settings_translation_timing_live(),
            msgs.settings_translation_timing_finalized(),
            "translation translate subtitle firefox bergamot bilingual language eng rus models",
        ),
    );
    const support_match = $derived(
        match(
            msgs.settings_support_heading(),
            msgs.settings_bug_report_desc(),
            msgs.settings_bug_report_button(),
            "support bug report",
        ),
    );
    const any_match = $derived(
        audio_match ||
            preset_match ||
            advanced_segment_match ||
            model_match ||
            translation_match ||
            support_match,
    );

    $effect(() => {
        if (!app_state.ready) return;
        const saved = settingsValues($state.snapshot(app_state.obj));
        untrack(() => editor.reconcile(saved));
    });
    onMount(() => {
        disposed = false;
        void loadDevices();
        void editor.syncModelStatus();
        const disconnectModelProgress = editor.connectModelProgress();
        const refresh = () => {
            if (!document.hidden) void loadDevices(true);
        };
        const timer = setInterval(refresh, 2000);
        window.addEventListener("focus", refresh);
        document.addEventListener("visibilitychange", refresh);
        return () => {
            disposed = true;
            disconnectModelProgress();
            clearTimeout(copy_timer);
            clearInterval(timer);
            window.removeEventListener("focus", refresh);
            document.removeEventListener("visibilitychange", refresh);
        };
    });
    function loadDevices(background = false): Promise<void> {
        if (devices_request) return devices_request;
        if (!background) devices_loading = true;
        devices_request = (async () => {
            try {
                const result = await commands.getAudioDevices();
                if (disposed) return;
                if (result.status === "error") throw result.error;
                if (JSON.stringify(devices) !== JSON.stringify(result.data))
                    devices = result.data;
                device_error = null;
                device_report = null;
            } catch (error) {
                if (disposed) return;
                if (device_report?.error.message !== errorDetails(error))
                    device_report = captureInlineError(
                        error,
                        "settings.devices",
                    );
                device_error =
                    error && typeof error === "object" && "kind" in error
                        ? (error as AudioError)
                        : {
                              kind: "service_unavailable",
                              details: String(error),
                          };
            } finally {
                if (!disposed) devices_loading = false;
                devices_request = null;
            }
        })();
        return devices_request;
    }
    function changeDevice(id: string) {
        const device = devices.find((device) => device.id === id);
        if (device)
            editor.edit({
                ...values,
                current_device: savedAudioDevice(device),
            });
    }
    function editSegmentation(patch: Partial<typeof values.segmentation>) {
        editor.edit({
            ...values,
            segmentation: {
                ...values.segmentation,
                ...patch,
            },
        });
    }
    function changeSegmentationPreset(next: string) {
        if (
            next === "responsive" ||
            next === "balanced" ||
            next === "relaxed"
        ) {
            editor.edit({
                ...values,
                segmentation: { ...SEGMENTATION_PRESETS[next] },
            });
        }
    }
    function changeMaxWords(raw: number) {
        const snapped =
            raw === 5
                ? values.segmentation.max_segment_words === 0
                    ? 10
                    : 0
                : raw;
        editSegmentation({ max_segment_words: snapped });
    }
    async function chooseModelDirectory() {
        try {
            const path = await open({
                directory: true,
                multiple: false,
            });
            if (typeof path === "string")
                editor.chooseModel(
                    saved_mode === "custom" && path === app_state.obj.model_path
                        ? null
                        : { kind: "custom", path },
                );
        } catch (error) {
            showActionError(
                msgs.settings_file_error,
                msgs.settings_retry_help,
                error,
                "settings_file_error",
            );
        }
    }
    function changeModelMode(next: string) {
        if (next === "en" || next === "ru" || next === "custom") {
            editor.selectModelMode(next);
        }
    }
    async function retryModel() {
        if (model_card_state.kind !== "error") return;
        if (model_card_state.source === "apply") {
            await editor.apply();
            return;
        }
        if (active_mode === "en" || active_mode === "ru") {
            editor.chooseModel({ kind: "managed", language: active_mode });
            await editor.apply();
        } else if (displayed_path) {
            editor.chooseModel({ kind: "custom", path: displayed_path });
            await editor.apply();
        }
    }
    function reportModelError() {
        if (editor.model_error) {
            openErrorReport(editor.error_report);
        } else {
            openErrorReport();
        }
    }
    async function retryTranslation() {
        await editor.retryTranslation();
    }
    function reportTranslationError() {
        if (editor.translation_error) {
            openErrorReport(editor.error_report);
        } else {
            openErrorReport();
        }
    }
    async function copyPath() {
        try {
            await navigator.clipboard.writeText(displayed_path);
            copied = true;
            clearTimeout(copy_timer);
            copy_timer = setTimeout(() => (copied = false), 1500);
        } catch (error) {
            showActionError(
                msgs.settings_copy_error,
                msgs.settings_retry_help,
                error,
                "settings_copy_error",
            );
        }
    }
    async function apply() {
        await editor.apply();
    }
</script>

<svelte:window bind:innerHeight={window_height} />

<div
    class="product-scrybe flex min-h-full flex-col wrap-anywhere"
    data-settings-editor
>
    <div class="mx-auto w-full max-w-3xl flex-1 px-4 pt-6 pb-8 sm:px-6">
        <div class="mb-6 flex flex-wrap items-center justify-between gap-4">
            <p class="text-muted-foreground text-sm leading-5">
                {msgs.settings_subtitle()}
            </p>
            <div class="relative w-full sm:w-64">
                <Search
                    class="text-muted-foreground pointer-events-none absolute top-2.5 left-3 size-4"
                />
                <Input
                    id="settings-search"
                    type="search"
                    aria-label={msgs.settings_search_placeholder()}
                    placeholder={msgs.settings_search_placeholder()}
                    bind:value={search}
                    class="pr-10 pl-9"
                />
                {#if search}
                    <Button
                        variant="ghost"
                        size="icon"
                        class="absolute top-0.5 right-0.5 size-8"
                        aria-label={msgs.settings_clear_search()}
                        onclick={() => (search = "")}
                    >
                        <X class="size-4" />
                    </Button>
                {/if}
            </div>
        </div>
        {#if !any_match}
            <div
                class="text-muted-foreground py-8 text-sm"
                role="status"
                data-settings-no-results
            >
                <p>{msgs.settings_no_results()}</p>
                <Button
                    class="mt-3"
                    variant="outline"
                    size="sm"
                    onclick={() => (search = "")}
                >
                    {msgs.settings_clear_search()}
                </Button>
            </div>
        {/if}
        {#if audio_match || preset_match || advanced_segment_match}
            <Panel
                aria-labelledby="settings-audio-heading"
                class="mb-7"
                data-settings-section="audio"
            >
                <h2
                    id="settings-audio-heading"
                    class="mb-4 flex items-center gap-2 text-base font-semibold"
                >
                    <Mic
                        class="text-muted-foreground size-5 shrink-0"
                        aria-hidden="true"
                    />
                    {msgs.settings_audio_heading()}
                </h2>
                {#if audio_match}
                    <div class="mb-5 grid grid-cols-1 gap-2">
                        <div
                            class="flex flex-wrap items-center justify-between gap-3"
                        >
                            <Label for="device-select">
                                {msgs.audio_device_label()}
                            </Label>
                            <Button
                                id="settings-refresh-devices"
                                variant="ghost"
                                size="sm"
                                disabled={disabled || devices_loading}
                                onclick={() => loadDevices()}
                            >
                                {msgs.settings_refresh()}
                            </Button>
                        </div>
                        <Select.Root
                            type="single"
                            value={values.current_device.id}
                            onValueChange={changeDevice}
                            disabled={disabled ||
                                devices_loading ||
                                Boolean(device_error)}
                        >
                            <Select.Trigger
                                id="device-select"
                                aria-describedby="settings-source-description"
                                class="h-auto min-h-9 text-left [&>span]:min-w-0 [&>span]:truncate"
                            >
                                {devices_loading
                                    ? msgs.settings_loading()
                                    : device_label}
                            </Select.Trigger>
                            <Select.Content
                                bounded
                                class="settings-device-menu [&_[data-select-viewport]]:[overflow-anchor:none]"
                                collisionPadding={16}
                            >
                                {#if (missing_device || device_error) && values.current_device.id && !devices.some((device) => device.id === values.current_device.id)}
                                    <Select.Item
                                        value={values.current_device.id}
                                        disabled
                                        label={device_label}
                                    />
                                {/if}
                                {#each device_groups as group (group.kind)}
                                    <Select.Group>
                                        {#if group.kind}
                                            <Select.GroupHeading>
                                                {group.kind === "input"
                                                    ? msgs.audio_group_inputs()
                                                    : msgs.audio_group_outputs()}
                                            </Select.GroupHeading>
                                        {/if}
                                        {#each group.devices as device (device.id)}
                                            <Select.Item
                                                value={device.id}
                                                label={optionLabel(device)}
                                                disabled={device.is_default &&
                                                    device.kind !== null &&
                                                    !device.name}
                                                class="break-words whitespace-normal"
                                            />
                                        {/each}
                                    </Select.Group>
                                {/each}
                            </Select.Content>
                        </Select.Root>
                        <p
                            id="settings-source-description"
                            class="text-muted-foreground text-sm leading-5"
                        >
                            {msgs.settings_source_desc()}
                        </p>
                        {#if device_error}<p
                                class="text-destructive text-sm"
                                role="alert"
                            >
                                {device_error.kind === "service_unavailable"
                                    ? msgs.audio_service_unavailable()
                                    : msgs.settings_devices_error()}
                            </p>
                            <Button
                                variant="ghost"
                                size="sm"
                                class="w-fit"
                                onclick={() => openErrorReport(device_report)}
                            >
                                {msgs.inbound_report()}
                            </Button>{/if}
                        {#if missing_device}<p
                                class="text-status-warn text-sm"
                                role="status"
                            >
                                {unsupported_device
                                    ? msgs.audio_legacy_device()
                                    : msgs.settings_device_missing()}
                            </p>{/if}
                    </div>
                {/if}
                {#if preset_match}
                    <div
                        class="mb-5 grid grid-cols-1 gap-3"
                        data-settings-control="segmentation-preset"
                    >
                        <div class="flex items-baseline justify-between gap-4">
                            <Label>
                                {msgs.settings_segmentation_heading()}
                            </Label>
                            {#if active_segmentation_preset === "custom"}
                                <span
                                    class="text-muted-foreground shrink-0 font-mono text-xs"
                                    data-segmentation-custom
                                >
                                    {msgs.settings_segmentation_preset_custom()}
                                </span>
                            {/if}
                        </div>
                        <ToggleGroup.Root
                            type="single"
                            value={active_segmentation_preset === "custom"
                                ? ""
                                : active_segmentation_preset}
                            onValueChange={changeSegmentationPreset}
                            {disabled}
                            aria-label={msgs.settings_segmentation_heading()}
                            class="h-auto w-fit max-w-full flex-wrap"
                        >
                            {#each segmentation_preset_options as option (option.value)}
                                <ToggleGroup.Item
                                    id={`settings-segmentation-${option.value}`}
                                    value={option.value}
                                    class="h-auto px-3 py-1.5 text-sm"
                                >
                                    {option.label()}
                                </ToggleGroup.Item>
                            {/each}
                        </ToggleGroup.Root>
                        <p class="text-muted-foreground text-sm leading-5">
                            {msgs.settings_segmentation_desc()}
                        </p>
                    </div>
                {/if}
                {#if advanced_segment_match}
                    <Disclosure
                        id="settings-audio-advanced"
                        title={msgs.settings_advanced()}
                        locked={searching}
                        open={searching || editor.audio_open}
                        onOpenChange={(open) => {
                            if (!searching) editor.audio_open = open;
                        }}
                    >
                        <div class="grid grid-cols-1 gap-5">
                            {#if sentence_match}
                                <ToggleField
                                    id="break-on-sentences"
                                    label={msgs.settings_break_on_sentences()}
                                    description={msgs.settings_break_on_sentences_desc()}
                                    checked={values.segmentation
                                        .break_on_sentences}
                                    {disabled}
                                    onchange={(checked) =>
                                        editSegmentation({
                                            break_on_sentences: checked,
                                        })}
                                />
                            {/if}
                            {#if pause_match}
                                <div
                                    class="grid grid-cols-1 gap-3"
                                    data-settings-control="pause-ms"
                                >
                                    <div
                                        class="flex items-baseline justify-between gap-4"
                                    >
                                        <Label for="pause-ms">
                                            {msgs.settings_pause_break_delay()}
                                        </Label>
                                        <span
                                            class="text-muted-foreground shrink-0 font-mono text-xs"
                                        >
                                            {msgs.settings_seconds({
                                                seconds: pause_seconds_label,
                                            })}
                                        </span>
                                    </div>
                                    <Slider
                                        id="pause-ms"
                                        type="single"
                                        value={values.segmentation.pause_ms}
                                        min={400}
                                        max={3000}
                                        step={100}
                                        {disabled}
                                        aria-label={msgs.settings_pause_break_delay()}
                                        aria-valuetext={msgs.settings_seconds({
                                            seconds: pause_seconds_label,
                                        })}
                                        onValueChange={(value) =>
                                            editSegmentation({
                                                pause_ms: value,
                                            })}
                                    />
                                    <p
                                        class="text-muted-foreground text-sm leading-5"
                                    >
                                        {msgs.settings_pause_break_delay_desc()}
                                    </p>
                                </div>
                            {/if}
                            {#if max_duration_match}
                                <div
                                    class="grid grid-cols-1 gap-3"
                                    data-settings-control="max-segment-s"
                                >
                                    <div
                                        class="flex items-baseline justify-between gap-4"
                                    >
                                        <Label for="max-segment-s">
                                            {msgs.settings_max_segment_duration()}
                                        </Label>
                                        <span
                                            class="text-muted-foreground shrink-0 font-mono text-xs"
                                        >
                                            {msgs.settings_seconds({
                                                seconds:
                                                    values.segmentation
                                                        .max_segment_s,
                                            })}
                                        </span>
                                    </div>
                                    <Slider
                                        id="max-segment-s"
                                        type="single"
                                        value={values.segmentation
                                            .max_segment_s}
                                        min={10}
                                        max={90}
                                        step={5}
                                        {disabled}
                                        aria-label={msgs.settings_max_segment_duration()}
                                        aria-valuetext={msgs.settings_seconds({
                                            seconds:
                                                values.segmentation
                                                    .max_segment_s,
                                        })}
                                        onValueChange={(value) =>
                                            editSegmentation({
                                                max_segment_s: value,
                                            })}
                                    />
                                    <p
                                        class="text-muted-foreground text-sm leading-5"
                                    >
                                        {msgs.settings_max_segment_duration_desc()}
                                    </p>
                                </div>
                            {/if}
                            {#if max_words_match}
                                <div
                                    class="grid grid-cols-1 gap-3"
                                    data-settings-control="max-segment-words"
                                >
                                    <div
                                        class="flex items-baseline justify-between gap-4"
                                    >
                                        <Label for="max-segment-words">
                                            {msgs.settings_max_segment_words()}
                                        </Label>
                                        <span
                                            class="text-muted-foreground shrink-0 font-mono text-xs"
                                        >
                                            {values.segmentation
                                                .max_segment_words === 0
                                                ? msgs.settings_off()
                                                : msgs.settings_words({
                                                      words: values.segmentation
                                                          .max_segment_words,
                                                  })}
                                        </span>
                                    </div>
                                    <Slider
                                        id="max-segment-words"
                                        type="single"
                                        value={values.segmentation
                                            .max_segment_words}
                                        min={0}
                                        max={80}
                                        step={5}
                                        {disabled}
                                        aria-label={msgs.settings_max_segment_words()}
                                        aria-valuetext={values.segmentation
                                            .max_segment_words === 0
                                            ? msgs.settings_off()
                                            : msgs.settings_words({
                                                  words: values.segmentation
                                                      .max_segment_words,
                                              })}
                                        onValueChange={changeMaxWords}
                                    />
                                    <p
                                        class="text-muted-foreground text-sm leading-5"
                                    >
                                        {msgs.settings_max_segment_words_desc()}
                                    </p>
                                </div>
                            {/if}
                        </div>
                    </Disclosure>
                {/if}
            </Panel>
        {/if}
        {#if model_match}
            <Panel
                aria-labelledby="settings-model-heading"
                class="mb-7"
                data-settings-section="model"
            >
                <h2
                    id="settings-model-heading"
                    class="mb-4 flex items-center gap-2 text-base font-semibold"
                >
                    <Brain
                        class="text-muted-foreground size-5 shrink-0"
                        aria-hidden="true"
                    />
                    {msgs.settings_model_heading()}
                </h2>
                <div
                    class="grid grid-cols-1 gap-4"
                    data-settings-control="model-source"
                >
                    <p class="text-muted-foreground text-sm leading-5">
                        {msgs.settings_model_desc()}
                    </p>
                    <ToggleGroup.Root
                        type="single"
                        value={active_mode}
                        onValueChange={changeModelMode}
                        {disabled}
                        aria-label={msgs.settings_model_heading()}
                        class="h-auto w-fit max-w-full flex-wrap"
                    >
                        {#each model_options as option (option.value)}
                            <ToggleGroup.Item
                                id={`settings-model-${option.value}`}
                                value={option.value}
                                class="h-auto px-3 py-1.5 text-sm"
                            >
                                {option.label()}
                            </ToggleGroup.Item>
                        {/each}
                    </ToggleGroup.Root>
                    <p class="text-muted-foreground text-sm leading-5">
                        {active_mode === "custom"
                            ? msgs.settings_custom_desc()
                            : msgs.settings_model_managed_desc()}
                    </p>
                    <ModelStatusCard
                        state={model_card_state}
                        mode={active_mode}
                        {disabled}
                        retryBlocked={editor.requires_stop}
                        onChooseFolder={chooseModelDirectory}
                        onRetry={retryModel}
                        onReportError={reportModelError}
                    />
                    {#if active_mode === "custom"}
                        <div
                            class="flex flex-wrap items-center justify-between gap-3"
                        >
                            <p class="text-muted-foreground text-xs">
                                {msgs.settings_model_path_label()}
                            </p>
                            <Button
                                id="settings-copy-path"
                                variant="ghost"
                                size="sm"
                                disabled={!displayed_path}
                                onclick={copyPath}
                            >
                                <IconMorph class="size-4">
                                    <IconMorphLayer
                                        active={copied}
                                        class="text-scrybe"
                                    >
                                        <CheckTrace
                                            active={copied}
                                            class="size-4"
                                        />
                                    </IconMorphLayer>
                                    <IconMorphLayer active={!copied}>
                                        <Copy class="size-4" />
                                    </IconMorphLayer>
                                </IconMorph>
                                {copied
                                    ? msgs.settings_cache_copied()
                                    : msgs.settings_cache_copy_aria()}
                            </Button>
                        </div>
                        <p
                            class="bg-background border-border rounded-md border p-3 font-mono text-xs leading-5 break-all"
                        >
                            {displayed_path ||
                                msgs.settings_model_path_placeholder()}
                        </p>
                    {/if}
                </div>
            </Panel>
        {/if}
        {#if translation_match}
            <TranslationSection
                value={values.translation}
                asrMode={active_mode}
                cardState={translation_card_state}
                {disabled}
                retryBlocked={editor.requires_stop}
                onchange={(translation) =>
                    editor.edit({
                        ...values,
                        translation,
                    })}
                onRetry={retryTranslation}
                onReportError={reportTranslationError}
            />
        {/if}
        {#if support_match}
            <Panel
                aria-labelledby="settings-support-heading"
                data-settings-section="support"
            >
                <h2
                    id="settings-support-heading"
                    class="flex items-center gap-2 text-base font-semibold"
                >
                    <LifeBuoy
                        class="text-muted-foreground size-5 shrink-0"
                        aria-hidden="true"
                    />
                    {msgs.settings_support_heading()}
                </h2>
                <p class="text-muted-foreground mt-2 text-sm leading-5">
                    {msgs.settings_bug_report_desc()}
                </p>
                <Button
                    id="settings-report"
                    variant="outline"
                    size="sm"
                    class="mt-4"
                    onclick={() => openErrorReport()}
                >
                    {msgs.settings_bug_report_button()}
                </Button>
            </Panel>
        {/if}
    </div>
    <footer
        bind:clientHeight={footer_height}
        class:sticky={footer_height < window_height * 0.4}
        class="settings-footer border-border bg-background bottom-0 z-20 border-t py-3"
    >
        <div class="grid min-w-0 gap-3">
            {#if editor.has_footer_error || editor.requires_stop}
                <div class="mx-auto grid w-full max-w-3xl min-w-0 gap-3 px-4">
                    {#if editor.has_footer_error && editor.error}
                        <div
                            class="grid grid-cols-1 gap-2 text-sm"
                            data-settings-error
                        >
                            <p class="text-destructive" role="alert">
                                {error_messages[editor.error.kind]()}
                            </p>
                            <p class="text-muted-foreground">
                                {msgs.settings_error_pending()}
                            </p>
                            <details class="text-muted-foreground text-xs">
                                <summary
                                    class="focus-visible:outline-scrybe w-fit cursor-pointer rounded-md py-1 focus-visible:outline-2"
                                >
                                    {msgs.settings_technical_details()}
                                </summary>
                                <pre
                                    class="mt-2 max-h-32 overflow-auto font-mono leading-5 break-words whitespace-pre-wrap">{editor
                                        .error.details}</pre>
                            </details>
                            <Button
                                variant="ghost"
                                size="sm"
                                class="w-fit"
                                onclick={() =>
                                    openErrorReport(editor.error_report)}
                            >
                                {msgs.inbound_report()}
                            </Button>
                        </div>
                    {/if}
                    {#if editor.requires_stop}<p
                            class="text-status-warn text-sm leading-5"
                            role="status"
                            id="settings-stop-notice"
                        >
                            {msgs.settings_stop_first()}
                        </p>{/if}
                </div>
            {/if}
            <div class="footer-actions">
                <div class="footer-commit-actions">
                    <ApplyStatus
                        class="footer-status"
                        statusAttr="settings"
                        dirty={editor.dirty}
                        busy={editor.busy}
                        hasError={Boolean(editor.error)}
                        applySequence={editor.applySequence}
                        result={editor.lastResult}
                        dirtyLabel={msgs.settings_pending()}
                        workingLabel={msgs.settings_applying()}
                        appliedLabel={msgs.settings_applied()}
                        errorLabel={msgs.apply_status_error()}
                    />
                    <Tooltip.Root>
                        <Tooltip.Trigger>
                            {#snippet child({ props })}
                                <Button
                                    {...props}
                                    id="settings-reset"
                                    variant="ghost"
                                    size="icon"
                                    class="text-muted-foreground hover:text-foreground size-8 shrink-0"
                                    aria-label={msgs.settings_reset_advanced()}
                                    {disabled}
                                    onclick={() => editor.reset()}
                                >
                                    <RotateCcw
                                        class="size-4"
                                        aria-hidden="true"
                                    />
                                </Button>
                            {/snippet}
                        </Tooltip.Trigger>
                        <Tooltip.Content side="top">
                            {msgs.settings_reset_advanced()}
                        </Tooltip.Content>
                    </Tooltip.Root>
                    <Button
                        id="settings-discard"
                        variant="ghost"
                        size="sm"
                        disabled={disabled || !editor.dirty}
                        onclick={() => editor.discard()}
                    >
                        {msgs.settings_discard()}
                    </Button>
                    <Button
                        id="settings-apply"
                        variant="default"
                        size="sm"
                        disabled={disabled ||
                            !editor.dirty ||
                            editor.requires_stop}
                        aria-busy={editor.busy}
                        aria-describedby={editor.requires_stop
                            ? "settings-stop-notice"
                            : undefined}
                        onclick={apply}
                    >
                        {#if editor.busy}<LoaderCircle
                                class="size-4 animate-spin motion-reduce:animate-none"
                            />{/if}
                        {msgs.settings_apply()}
                    </Button>
                </div>
            </div>
        </div>
    </footer>
</div>

<style>
    .settings-footer {
        container: footer / inline-size;
    }
    .footer-actions {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        gap: 0.75rem;
        padding: 0 1rem;
    }
    .footer-commit-actions {
        display: flex;
        flex-wrap: wrap;
        align-items: center;
        justify-content: flex-end;
        gap: 0.75rem;
        margin-left: auto;
    }
    @container footer (max-width: 32rem) {
        .footer-actions {
            display: grid;
            grid-template-columns: minmax(0, 1fr);
        }
        .footer-commit-actions {
            margin-left: 0;
        }
        .footer-actions :global(.footer-status) {
            width: 100%;
        }
    }
</style>
