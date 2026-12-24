import { test } from "vitest";
import assert from "node:assert/strict";
import type {
    CachedTranslationModel,
    TranslationModelProgress,
    TranslationRuntimeState_Serialize as TranslationRuntimeState,
} from "$lib/bindings";
import {
    deriveTranslationCardState,
    isTranslationErrorKind,
    resolveTranslationPair,
    translationProgressMatchesPair,
} from "$lib/settings/translation-status";

const readyRuntime: TranslationRuntimeState = {
    status: "ready",
    source_language: "eng",
    target_language: "rus",
    model_name: "mozilla-v3.0-eng-rus",
    model_version: "3.0",
    model_id: "mozilla-v3.0-eng-rus",
    reason: "",
};

const disabledRuntime: TranslationRuntimeState = {
    status: "disabled",
    source_language: null,
    target_language: null,
    model_name: "",
    model_version: "",
    model_id: "",
    reason: "",
};

const cachedEngRus: CachedTranslationModel = {
    source: "eng",
    target: "rus",
    name: "mozilla-v3.0-eng-rus",
    version: "3.0",
};

test("resolveTranslationPair handles off, same-language, managed, and custom modes", () => {
    assert.deepEqual(resolveTranslationPair("en", null), { kind: "off" });
    assert.deepEqual(resolveTranslationPair("en", "eng"), {
        kind: "same_language",
        language: "eng",
    });
    assert.deepEqual(resolveTranslationPair("ru", "rus"), {
        kind: "same_language",
        language: "rus",
    });
    assert.deepEqual(resolveTranslationPair("en", "rus"), {
        kind: "pair",
        pair: { source: "eng", target: "rus" },
    });
    assert.deepEqual(resolveTranslationPair("ru", "eng"), {
        kind: "pair",
        pair: { source: "rus", target: "eng" },
    });
    assert.deepEqual(resolveTranslationPair("custom", "rus"), {
        kind: "pair",
        pair: { source: "eng", target: "rus" },
    });
    assert.deepEqual(resolveTranslationPair("custom", "eng"), {
        kind: "pair",
        pair: { source: "rus", target: "eng" },
    });
});

test("isTranslationErrorKind routes only translation_download errors", () => {
    assert.equal(isTranslationErrorKind("translation_download"), true);
    assert.equal(isTranslationErrorKind("download"), false);
    assert.equal(isTranslationErrorKind("model_load"), false);
    assert.equal(isTranslationErrorKind("save"), false);
});

test("translationProgressMatchesPair compares source and target codes", () => {
    const progress: TranslationModelProgress = {
        origin: "apply",
        source: "eng",
        target: "rus",
        stage: "downloading",
        model_name: "mozilla-v3.0-eng-rus",
        downloaded_bytes: 100,
        total_bytes: 200,
        completed_files: 1,
        total_files: 3,
    };
    assert.equal(
        translationProgressMatchesPair(progress, {
            source: "eng",
            target: "rus",
        }),
        true,
    );
    assert.equal(
        translationProgressMatchesPair(progress, {
            source: "rus",
            target: "eng",
        }),
        false,
    );
});

test("deriveTranslationCardState returns null when off and same_language when matching ASR", () => {
    assert.equal(
        deriveTranslationCardState({
            activeAsrMode: "en",
            savedAsrMode: "en",
            draftTarget: null,
            savedTarget: null,
            runtime: disabledRuntime,
            activeProgress: null,
            cachedModels: [],
            applyError: null,
        }),
        null,
    );
    assert.deepEqual(
        deriveTranslationCardState({
            activeAsrMode: "en",
            savedAsrMode: "en",
            draftTarget: "eng",
            savedTarget: null,
            runtime: disabledRuntime,
            activeProgress: null,
            cachedModels: [],
            applyError: null,
        }),
        { kind: "same_language", language: "eng" },
    );
});

test("deriveTranslationCardState distinguishes uncached vs cached pending switches", () => {
    assert.deepEqual(
        deriveTranslationCardState({
            activeAsrMode: "en",
            savedAsrMode: "en",
            draftTarget: "rus",
            savedTarget: null,
            runtime: disabledRuntime,
            activeProgress: null,
            cachedModels: [],
            applyError: null,
        }),
        {
            kind: "pending",
            pair: { source: "eng", target: "rus" },
            cached: null,
        },
    );

    assert.deepEqual(
        deriveTranslationCardState({
            activeAsrMode: "en",
            savedAsrMode: "en",
            draftTarget: "rus",
            savedTarget: null,
            runtime: disabledRuntime,
            activeProgress: null,
            cachedModels: [cachedEngRus],
            applyError: null,
        }),
        {
            kind: "pending",
            pair: { source: "eng", target: "rus" },
            cached: cachedEngRus,
        },
    );
});

test("deriveTranslationCardState prioritizes apply progress over pending and error states", () => {
    const downloading: TranslationModelProgress = {
        origin: "apply",
        source: "eng",
        target: "rus",
        stage: "downloading",
        model_name: "mozilla-v3.0-eng-rus",
        downloaded_bytes: 17500000,
        total_bytes: 35000000,
        completed_files: 1,
        total_files: 3,
    };
    assert.deepEqual(
        deriveTranslationCardState({
            activeAsrMode: "en",
            savedAsrMode: "en",
            draftTarget: "rus",
            savedTarget: null,
            runtime: disabledRuntime,
            activeProgress: downloading,
            cachedModels: [],
            applyError: { kind: "translation_download", details: "stale" },
        }),
        {
            kind: "progress",
            stage: "downloading",
            indeterminate: false,
            percent: 50,
            downloadedBytes: 17500000,
            totalBytes: 35000000,
            pair: { source: "eng", target: "rus" },
            modelName: "mozilla-v3.0-eng-rus",
        },
    );
});

test("deriveTranslationCardState handles startup progress, runtime states, and apply errors", () => {
    const startupProgress: TranslationModelProgress = {
        origin: "startup",
        source: "eng",
        target: "rus",
        stage: "installing",
        model_name: "mozilla-v3.0-eng-rus",
        downloaded_bytes: 60,
        total_bytes: 100,
        completed_files: 2,
        total_files: 3,
    };
    const startup = deriveTranslationCardState({
        activeAsrMode: "en",
        savedAsrMode: "en",
        draftTarget: "rus",
        savedTarget: "rus",
        runtime: { ...readyRuntime, status: "downloading" },
        activeProgress: startupProgress,
        cachedModels: [],
        applyError: null,
    });
    assert.equal(startup?.kind, "progress");
    if (startup?.kind === "progress") {
        assert.equal(startup.stage, "installing");
        assert.equal(startup.percent, 60);
    }

    assert.deepEqual(
        deriveTranslationCardState({
            activeAsrMode: "en",
            savedAsrMode: "en",
            draftTarget: "rus",
            savedTarget: "rus",
            runtime: readyRuntime,
            activeProgress: null,
            cachedModels: [cachedEngRus],
            applyError: null,
        }),
        {
            kind: "ready",
            pair: { source: "eng", target: "rus" },
            modelName: "mozilla-v3.0-eng-rus",
            version: "3.0",
        },
    );

    assert.deepEqual(
        deriveTranslationCardState({
            activeAsrMode: "en",
            savedAsrMode: "en",
            draftTarget: "rus",
            savedTarget: "rus",
            runtime: { ...readyRuntime, status: "model_missing" },
            activeProgress: null,
            cachedModels: [],
            applyError: null,
        }),
        { kind: "missing", pair: { source: "eng", target: "rus" } },
    );

    assert.deepEqual(
        deriveTranslationCardState({
            activeAsrMode: "en",
            savedAsrMode: "en",
            draftTarget: "rus",
            savedTarget: "rus",
            runtime: {
                ...readyRuntime,
                status: "unavailable",
                reason: "network offline",
            },
            activeProgress: null,
            cachedModels: [],
            applyError: null,
        }),
        {
            kind: "error",
            source: "runtime",
            details: "network offline",
            pair: { source: "eng", target: "rus" },
        },
    );

    assert.deepEqual(
        deriveTranslationCardState({
            activeAsrMode: "en",
            savedAsrMode: "en",
            draftTarget: "rus",
            savedTarget: null,
            runtime: disabledRuntime,
            activeProgress: null,
            cachedModels: [],
            applyError: {
                kind: "translation_download",
                details: "timeout",
            },
        }),
        {
            kind: "error",
            source: "apply",
            details: "timeout",
            pair: { source: "eng", target: "rus" },
        },
    );
});
