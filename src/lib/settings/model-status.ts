import type {
    AsrRuntimeState_Serialize as AsrRuntimeState,
    CachedLanguageModel,
    ModelLanguage,
    ModelProgress,
    ModelProgressStage,
    ModelSelection,
    SettingsError,
    SettingsErrorKind,
} from "$lib/bindings";
import { modelFilename } from "$lib/settings/values.js";

export type ModelMode = "en" | "ru" | "custom";

export type ModelCardState =
    | {
          kind: "progress";
          stage: ModelProgressStage;
          indeterminate: boolean;
          percent: number | null;
          downloadedBytes: number;
          totalBytes: number;
          modelName: string;
          language: ModelLanguage | null;
      }
    | {
          kind: "error";
          source: "apply" | "runtime";
          errorKind: SettingsErrorKind | null;
          details: string;
          language: ModelLanguage | null;
      }
    | {
          kind: "pending_managed";
          language: ModelLanguage;
          cached: CachedLanguageModel | null;
      }
    | {
          kind: "pending_custom";
          filename: string;
      }
    | {
          kind: "custom_unselected";
      }
    | {
          kind: "ready";
          isCustom: boolean;
          modelName: string;
          version: string;
      }
    | {
          kind: "unconfigured";
      };

export interface ModelCardInput {
    activeMode: ModelMode;
    savedMode: ModelMode;
    draftModel: ModelSelection | null;
    savedModelPath: string;
    runtime: AsrRuntimeState;
    activeProgress: ModelProgress | null;
    cachedLanguages: CachedLanguageModel[];
    applyError: SettingsError | null;
}

export function isModelErrorKind(kind: SettingsErrorKind): boolean {
    return kind === "download" || kind === "model_load";
}

export function progressMatchesMode(
    target: ModelSelection,
    mode: ModelMode,
): boolean {
    return target.kind === "custom"
        ? mode === "custom"
        : target.language === mode;
}

export function formatMegabytes(bytes: number): string {
    const safe = Number.isFinite(bytes) && bytes > 0 ? bytes : 0;
    return (safe / (1024 * 1024)).toFixed(1);
}

export function computeProgressPercent(
    done: number,
    total: number,
): number | null {
    if (!Number.isFinite(total) || total <= 0) return null;
    const clamped = Math.max(0, Math.min(done, total));
    return Math.round((clamped / total) * 100);
}

function progressState(progress: ModelProgress): ModelCardState {
    const hasDeterminateStage =
        progress.stage === "downloading" || progress.stage === "installing";
    const percent = hasDeterminateStage
        ? computeProgressPercent(progress.downloaded_bytes, progress.total_bytes)
        : null;
    return {
        kind: "progress",
        stage: progress.stage,
        indeterminate: percent === null,
        percent,
        downloadedBytes: progress.downloaded_bytes,
        totalBytes: progress.total_bytes,
        modelName: progress.model_name,
        language:
            progress.target.kind === "managed"
                ? progress.target.language
                : null,
    };
}

export function deriveModelCardState(input: ModelCardInput): ModelCardState {
    const {
        activeMode,
        savedMode,
        draftModel,
        savedModelPath,
        runtime,
        activeProgress,
        cachedLanguages,
        applyError,
    } = input;

    if (
        activeProgress &&
        activeProgress.origin === "apply" &&
        progressMatchesMode(activeProgress.target, activeMode)
    ) {
        return progressState(activeProgress);
    }

    if (applyError && isModelErrorKind(applyError.kind)) {
        return {
            kind: "error",
            source: "apply",
            errorKind: applyError.kind,
            details: applyError.details,
            language:
                draftModel?.kind === "managed"
                    ? draftModel.language
                    : activeMode === "en" || activeMode === "ru"
                      ? activeMode
                      : null,
        };
    }

    if (draftModel?.kind === "managed") {
        const cached =
            cachedLanguages.find(
                (entry) => entry.language === draftModel.language,
            ) ?? null;
        return {
            kind: "pending_managed",
            language: draftModel.language,
            cached,
        };
    }

    if (draftModel?.kind === "custom") {
        return {
            kind: "pending_custom",
            filename: modelFilename(draftModel.path),
        };
    }

    if (
        activeMode === "custom" &&
        (savedMode !== "custom" || !savedModelPath.trim())
    ) {
        return { kind: "custom_unselected" };
    }

    if (
        activeProgress &&
        activeProgress.origin === "startup" &&
        progressMatchesMode(activeProgress.target, activeMode)
    ) {
        return progressState(activeProgress);
    }

    if (activeMode === savedMode) {
        if (
            runtime.status === "downloading" ||
            runtime.status === "loading"
        ) {
            return {
                kind: "progress",
                stage:
                    runtime.status === "downloading"
                        ? "downloading"
                        : "loading",
                indeterminate: true,
                percent: null,
                downloadedBytes: 0,
                totalBytes: 0,
                modelName: runtime.model_name,
                language: activeMode === "custom" ? null : activeMode,
            };
        }

        if (runtime.status === "unavailable") {
            return {
                kind: "error",
                source: "runtime",
                errorKind: null,
                details: runtime.reason,
                language: activeMode === "custom" ? null : activeMode,
            };
        }

        if (runtime.status === "ready") {
            const isCustom = activeMode === "custom";
            const fallbackName = isCustom
                ? modelFilename(savedModelPath)
                : "";
            return {
                kind: "ready",
                isCustom,
                modelName: runtime.model_name || fallbackName,
                version: isCustom ? "" : runtime.model_version,
            };
        }
    }

    return { kind: "unconfigured" };
}
