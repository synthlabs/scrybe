import type {
    CachedTranslationModel,
    ModelProgressStage,
    SettingsError,
    SettingsErrorKind,
    TranslationLanguage,
    TranslationModelProgress,
    TranslationRuntimeState_Serialize as TranslationRuntimeState,
} from "$lib/bindings";
import { computeProgressPercent, type ModelMode } from "./model-status";

export type TranslationPair = {
    source: TranslationLanguage;
    target: TranslationLanguage;
};

export type TranslationResolution =
    | { kind: "off" }
    | { kind: "same_language"; language: TranslationLanguage }
    | { kind: "pair"; pair: TranslationPair };

export type TranslationCardState =
    | {
          kind: "progress";
          stage: ModelProgressStage;
          indeterminate: boolean;
          percent: number | null;
          downloadedBytes: number;
          totalBytes: number;
          pair: TranslationPair;
          modelName: string;
      }
    | {
          kind: "error";
          source: "apply" | "runtime";
          details: string;
          pair: TranslationPair;
      }
    | {
          kind: "same_language";
          language: TranslationLanguage;
      }
    | {
          kind: "pending";
          pair: TranslationPair;
          cached: CachedTranslationModel | null;
      }
    | {
          kind: "ready";
          pair: TranslationPair;
          modelName: string;
          version: string;
      }
    | {
          kind: "missing";
          pair: TranslationPair;
      }
    | {
          kind: "paused";
          pair: TranslationPair;
      };

export interface TranslationCardInput {
    activeAsrMode: ModelMode;
    savedAsrMode: ModelMode;
    draftTarget: TranslationLanguage | null;
    savedTarget: TranslationLanguage | null;
    runtime: TranslationRuntimeState;
    activeProgress: TranslationModelProgress | null;
    cachedModels: CachedTranslationModel[];
    applyError: SettingsError | null;
}

export function isTranslationErrorKind(kind: SettingsErrorKind): boolean {
    return kind === "translation_download";
}

export function resolveTranslationPair(
    asrMode: ModelMode,
    target: TranslationLanguage | null,
): TranslationResolution {
    if (target === null) return { kind: "off" };
    if (asrMode === "en") {
        return target === "eng"
            ? { kind: "same_language", language: "eng" }
            : { kind: "pair", pair: { source: "eng", target: "rus" } };
    }
    if (asrMode === "ru") {
        return target === "rus"
            ? { kind: "same_language", language: "rus" }
            : { kind: "pair", pair: { source: "rus", target: "eng" } };
    }
    return target === "rus"
        ? { kind: "pair", pair: { source: "eng", target: "rus" } }
        : { kind: "pair", pair: { source: "rus", target: "eng" } };
}

export function sameTranslationPair(
    left: TranslationPair | null,
    right: TranslationPair | null,
): boolean {
    return (
        left !== null &&
        right !== null &&
        left.source === right.source &&
        left.target === right.target
    );
}

export function translationProgressMatchesPair(
    progress: TranslationModelProgress,
    pair: TranslationPair,
): boolean {
    return progress.source === pair.source && progress.target === pair.target;
}

export function findCachedTranslationModel(
    cachedModels: CachedTranslationModel[],
    pair: TranslationPair,
): CachedTranslationModel | null {
    return (
        cachedModels.find(
            (entry) =>
                entry.source === pair.source && entry.target === pair.target,
        ) ?? null
    );
}

function progressState(
    progress: TranslationModelProgress,
    pair: TranslationPair,
): TranslationCardState {
    const hasDeterminateStage =
        progress.stage === "downloading" || progress.stage === "installing";
    const percent = hasDeterminateStage
        ? computeProgressPercent(
              progress.downloaded_bytes,
              progress.total_bytes,
          )
        : null;
    return {
        kind: "progress",
        stage: progress.stage,
        indeterminate: percent === null,
        percent,
        downloadedBytes: progress.downloaded_bytes,
        totalBytes: progress.total_bytes,
        pair,
        modelName: progress.model_name,
    };
}

export function deriveTranslationCardState(
    input: TranslationCardInput,
): TranslationCardState | null {
    const {
        activeAsrMode,
        savedAsrMode,
        draftTarget,
        savedTarget,
        runtime,
        activeProgress,
        cachedModels,
        applyError,
    } = input;

    const active = resolveTranslationPair(activeAsrMode, draftTarget);
    if (active.kind === "off") return null;
    if (active.kind === "same_language") {
        return { kind: "same_language", language: active.language };
    }

    const { pair } = active;
    const saved = resolveTranslationPair(savedAsrMode, savedTarget);
    const savedPair = saved.kind === "pair" ? saved.pair : null;
    const cached = findCachedTranslationModel(cachedModels, pair);

    if (
        activeProgress &&
        activeProgress.origin === "apply" &&
        translationProgressMatchesPair(activeProgress, pair)
    ) {
        return progressState(activeProgress, pair);
    }

    if (applyError && isTranslationErrorKind(applyError.kind)) {
        return {
            kind: "error",
            source: "apply",
            details: applyError.details,
            pair,
        };
    }

    const isPendingSwitch =
        draftTarget !== savedTarget || !sameTranslationPair(pair, savedPair);
    if (isPendingSwitch) {
        return {
            kind: "pending",
            pair,
            cached,
        };
    }

    if (
        activeProgress &&
        activeProgress.origin === "startup" &&
        translationProgressMatchesPair(activeProgress, pair)
    ) {
        return progressState(activeProgress, pair);
    }

    if (runtime.status === "downloading") {
        return {
            kind: "progress",
            stage: "downloading",
            indeterminate: true,
            percent: null,
            downloadedBytes: 0,
            totalBytes: 0,
            pair,
            modelName: runtime.model_name,
        };
    }

    if (runtime.status === "unavailable") {
        return {
            kind: "error",
            source: "runtime",
            details: runtime.reason,
            pair,
        };
    }

    if (runtime.status === "paused") {
        return { kind: "paused", pair };
    }

    if (runtime.status === "ready") {
        return {
            kind: "ready",
            pair,
            modelName: runtime.model_name || cached?.name || "",
            version: runtime.model_version || cached?.version || "",
        };
    }

    if (runtime.status === "model_missing") {
        return { kind: "missing", pair };
    }

    if (cached) {
        return {
            kind: "ready",
            pair,
            modelName: cached.name,
            version: cached.version,
        };
    }

    return {
        kind: "progress",
        stage: "checking",
        indeterminate: true,
        percent: null,
        downloadedBytes: 0,
        totalBytes: 0,
        pair,
        modelName: "",
    };
}
