import { captureInlineError } from "$lib/errors";
import type { ErrorIncident } from "$utils/inbound/controller";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
    commands,
    type CachedLanguageModel,
    type CachedTranslationModel,
    type ModelProgress,
    type ModelSelection,
    type ModelSource,
    type SettingsError,
    type SettingsValues_Serialize as SettingsValues,
    type TranslationModelProgress,
} from "$lib/bindings";
import { DefaultAppState } from "$lib/defaults";
import { isModelErrorKind, type ModelMode } from "$lib/settings/model-status";
import {
    findCachedTranslationModel,
    isTranslationErrorKind,
    resolveTranslationPair,
} from "$lib/settings/translation-status";
import {
    modelFilename,
    reconcileValues,
    resetAdvanced,
    sameValues,
    settingsValues,
} from "$lib/settings/values.js";
import { app_state, internal_state } from "./state.svelte";

const copy = <T>(value: T): T => structuredClone($state.snapshot(value)) as T;

export type { ModelMode };

export function modelSourceMode(source: ModelSource): ModelMode {
    return source.kind === "custom" ? "custom" : source.language;
}

class SettingsEditor {
    draft: SettingsValues | null = $state(null);
    model: ModelSelection | null = $state(null);
    model_mode_draft: ModelMode | null = $state(null);
    audio_open = $state(false);
    model_open = $state(false);
    choices_open = $state(false);
    busy = $state(false);
    model_progress: ModelProgress | null = $state(null);
    cached_languages: CachedLanguageModel[] = $state([]);
    translation_progress: TranslationModelProgress | null = $state(null);
    cached_translation_models: CachedTranslationModel[] = $state([]);
    error: SettingsError | null = $state(null);
    error_report: ErrorIncident | null = $state(null);
    applySequence = $state(0);
    lastResult = $state<"idle" | "applied" | "error">("idle");
    private baseline: SettingsValues | null = null;

    get values(): SettingsValues {
        return this.draft ?? settingsValues(copy(app_state.obj));
    }
    get model_mode(): ModelMode {
        if (this.model?.kind === "managed") return this.model.language;
        if (this.model?.kind === "custom") return "custom";
        if (this.model_mode_draft !== null) return this.model_mode_draft;
        return modelSourceMode(app_state.obj.model_source);
    }
    get dirty() {
        return (
            this.model !== null ||
            (this.draft !== null &&
                !sameValues(this.draft, settingsValues(copy(app_state.obj))))
        );
    }
    get requires_stop() {
        return (
            (internal_state.obj.transcribe_running ||
                internal_state.obj.transcribe_starting) &&
            (this.model !== null ||
                this.values.current_device.id !==
                    app_state.obj.current_device.id ||
                !sameValues(
                    this.values.transcription_settings,
                    app_state.obj.transcription_settings,
                ))
        );
    }
    get model_error(): SettingsError | null {
        return this.error && isModelErrorKind(this.error.kind)
            ? this.error
            : null;
    }
    get translation_error(): SettingsError | null {
        return this.error && isTranslationErrorKind(this.error.kind)
            ? this.error
            : null;
    }
    get has_footer_error(): boolean {
        return (
            this.error !== null &&
            !isModelErrorKind(this.error.kind) &&
            !isTranslationErrorKind(this.error.kind)
        );
    }
    async syncModelStatus() {
        try {
            const snapshot = await commands.getModelStatus();
            if (snapshot && Array.isArray(snapshot.cached_languages)) {
                this.cached_languages = snapshot.cached_languages;
                if (
                    !this.busy ||
                    snapshot.active_progress?.origin === "apply"
                ) {
                    this.model_progress = snapshot.active_progress ?? null;
                }
            }
            if (snapshot && Array.isArray(snapshot.cached_translation_models)) {
                this.cached_translation_models =
                    snapshot.cached_translation_models;
                if (
                    !this.busy ||
                    snapshot.active_translation_progress?.origin === "apply"
                ) {
                    this.translation_progress =
                        snapshot.active_translation_progress ?? null;
                }
            }
        } catch {
            // Best-effort status hydration.
        }
    }
    connectModelProgress(): () => void {
        let active = true;
        let unlistenModel: UnlistenFn | undefined;
        let unlistenTranslation: UnlistenFn | undefined;
        void listen<ModelProgress | null>("model_progress", (event) => {
            if (!active) return;
            const previous = this.model_progress;
            this.model_progress = event.payload ?? null;
            if (previous !== null && this.model_progress === null) {
                void this.syncModelStatus();
            }
        }).then((fn) => {
            if (!active) {
                fn();
            } else {
                unlistenModel = fn;
            }
        });
        void listen<TranslationModelProgress | null>(
            "translation_model_progress",
            (event) => {
                if (!active) return;
                const previous = this.translation_progress;
                this.translation_progress = event.payload ?? null;
                if (previous !== null && this.translation_progress === null) {
                    void this.syncModelStatus();
                }
            },
        ).then((fn) => {
            if (!active) {
                fn();
            } else {
                unlistenTranslation = fn;
            }
        });
        return () => {
            active = false;
            unlistenModel?.();
            unlistenTranslation?.();
        };
    }
    reconcile(saved: SettingsValues) {
        if (this.draft && this.baseline)
            this.draft = reconcileValues(
                copy(this.draft),
                this.baseline,
                saved,
            ) as SettingsValues;
        else this.draft = copy(saved);
        this.baseline = copy(saved);
    }
    edit(values: SettingsValues) {
        if (this.busy || !app_state.ready) return;
        this.draft = copy(values);
        this.error = null;
        this.error_report = null;
        this.lastResult = "idle";
    }
    selectModelMode(mode: ModelMode) {
        if (this.busy || !app_state.ready) return;
        const saved = modelSourceMode(app_state.obj.model_source);
        if (mode === "en" || mode === "ru") {
            this.model_mode_draft = null;
            if (
                mode === saved &&
                internal_state.obj.asr_runtime.status !== "unavailable"
            ) {
                this.chooseModel(null);
            } else {
                this.chooseModel({ kind: "managed", language: mode });
            }
            return;
        }
        this.model_mode_draft = saved === "custom" ? null : "custom";
        this.model = null;
        this.error = null;
        this.error_report = null;
        this.lastResult = "idle";
    }
    chooseModel(model: ModelSelection | null) {
        if (this.busy || !app_state.ready) return;
        this.model = copy(model);
        if (model !== null) this.model_mode_draft = null;
        this.error = null;
        this.error_report = null;
        this.lastResult = "idle";
    }
    reset() {
        this.edit(resetAdvanced(copy(this.values), DefaultAppState));
    }
    discard() {
        if (this.busy) return;
        this.draft = settingsValues(copy(app_state.obj));
        this.baseline = copy(this.draft);
        this.model = null;
        this.model_mode_draft = null;
        this.error = null;
        this.error_report = null;
        this.lastResult = "idle";
    }
    async apply() {
        if (!app_state.ready || this.busy || !this.dirty || this.requires_stop)
            return false;
        return this.submitApply(copy(this.values), copy(this.model));
    }
    async retryTranslation() {
        if (!app_state.ready || this.busy) return false;
        if (this.dirty) {
            if (this.requires_stop) return false;
            return this.submitApply(copy(this.values), copy(this.model));
        }
        return this.submitApply(copy(this.values), null);
    }
    private async submitApply(
        values: SettingsValues,
        model: ModelSelection | null,
    ) {
        this.busy = true;
        this.error = null;
        this.error_report = null;
        if (model) {
            this.model_progress = {
                origin: "apply",
                target: copy(model),
                stage: model.kind === "managed" ? "checking" : "loading",
                model_name:
                    model.kind === "custom" ? modelFilename(model.path) : "",
                downloaded_bytes: 0,
                total_bytes: 0,
                completed_files: 0,
                total_files: 0,
            };
        }
        const resolvedTranslation = resolveTranslationPair(
            this.model_mode,
            values.translation.target_language,
        );
        if (
            resolvedTranslation.kind === "pair" &&
            !findCachedTranslationModel(
                this.cached_translation_models,
                resolvedTranslation.pair,
            )
        ) {
            this.translation_progress = {
                origin: "apply",
                source: resolvedTranslation.pair.source,
                target: resolvedTranslation.pair.target,
                stage: "checking",
                model_name: "",
                downloaded_bytes: 0,
                total_bytes: 0,
                completed_files: 0,
                total_files: 0,
            };
        }
        try {
            const result = await commands.applySettings({
                values,
                model,
            });
            if (result.status === "error") throw result.error;
            Object.assign(app_state.obj, result.data.values, {
                model_source: result.data.model_source,
                model_path: result.data.model_path,
            });
            this.draft = copy(result.data.values);
            this.baseline = copy(result.data.values);
            this.model = null;
            this.model_mode_draft = null;
            this.lastResult = "applied";
            this.applySequence += 1;
            void this.syncModelStatus();
            return true;
        } catch (error) {
            this.error_report = captureInlineError(error, "settings.apply");
            this.error =
                error &&
                typeof error === "object" &&
                "kind" in error &&
                "details" in error
                    ? (error as SettingsError)
                    : {
                          kind: "internal",
                          details:
                              error instanceof Error
                                  ? error.message
                                  : String(error),
                      };
            this.lastResult = "error";
            this.applySequence += 1;
            return false;
        } finally {
            if (this.model_progress?.origin === "apply") {
                this.model_progress = null;
            }
            if (this.translation_progress?.origin === "apply") {
                this.translation_progress = null;
            }
            this.busy = false;
        }
    }
}

export const settings_editor = new SettingsEditor();
