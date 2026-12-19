import { captureInlineError } from "$lib/errors";
import type { ErrorIncident } from "$utils/inbound/controller";
import { listen, type UnlistenFn } from "@tauri-apps/api/event";
import {
    commands,
    type ModelSelection,
    type ModelSource,
    type SettingsApplyPhase,
    type SettingsError,
    type SettingsValues_Serialize as SettingsValues,
} from "$lib/bindings";
import { DefaultAppState } from "$lib/defaults";
import {
    reconcileValues,
    resetAdvanced,
    sameValues,
    settingsValues,
} from "$lib/settings/values.js";
import { app_state, internal_state } from "./state.svelte";

const copy = <T>(value: T): T => structuredClone($state.snapshot(value)) as T;

export type ModelMode = "en" | "ru" | "custom";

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
    phase: SettingsApplyPhase = $state("applying");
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
        this.busy = true;
        this.error = null;
        this.error_report = null;
        this.phase =
            this.model?.kind === "managed"
                ? "downloading"
                : this.model
                  ? "loading"
                  : "applying";
        let unlisten: UnlistenFn | undefined;
        try {
            unlisten = await listen<SettingsApplyPhase>(
                "settings_apply_progress",
                (event) => {
                    this.phase = event.payload;
                },
            );
            const result = await commands.applySettings({
                values: copy(this.values),
                model: copy(this.model),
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
            unlisten?.();
            this.busy = false;
        }
    }
}

export const settings_editor = new SettingsEditor();
