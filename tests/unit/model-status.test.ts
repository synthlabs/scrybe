import { test } from "vitest";
import assert from "node:assert/strict";
import type {
    AsrRuntimeState_Serialize as AsrRuntimeState,
    CachedLanguageModel,
    ModelProgress,
} from "$lib/bindings";
import {
    computeProgressPercent,
    deriveModelCardState,
    formatMegabytes,
    isModelErrorKind,
    progressMatchesMode,
} from "$lib/settings/model-status";

const readyRuntime: AsrRuntimeState = {
    status: "ready",
    provider: "cpu",
    model_name: "Nemotron Speech Streaming 0.6B (160ms INT8)",
    model_version: "2026-01",
    model_id: "nemotron-en-0.6b-160ms-int8",
    reason: "",
};

const cachedEn: CachedLanguageModel = {
    language: "en",
    name: "Nemotron Speech Streaming 0.6B (160ms INT8)",
    version: "2026-01",
};

const cachedRu: CachedLanguageModel = {
    language: "ru",
    name: "T-One Russian CTC",
    version: "2026-01",
};

test("formatMegabytes and computeProgressPercent clamp and format cleanly", () => {
    assert.equal(formatMegabytes(0), "0.0");
    assert.equal(formatMegabytes(-50), "0.0");
    assert.equal(formatMegabytes(18.4 * 1024 * 1024), "18.4");
    assert.equal(computeProgressPercent(0, 0), null);
    assert.equal(computeProgressPercent(50, 100), 50);
    assert.equal(computeProgressPercent(150, 100), 100);
    assert.equal(computeProgressPercent(-10, 100), 0);
});

test("isModelErrorKind routes only download and model_load errors to the model card", () => {
    assert.equal(isModelErrorKind("download"), true);
    assert.equal(isModelErrorKind("translation_download"), false);
    assert.equal(isModelErrorKind("model_load"), true);
    assert.equal(isModelErrorKind("model_busy"), false);
    assert.equal(isModelErrorKind("busy"), false);
    assert.equal(isModelErrorKind("running"), false);
    assert.equal(isModelErrorKind("invalid_device"), false);
    assert.equal(isModelErrorKind("invalid_value"), false);
    assert.equal(isModelErrorKind("save"), false);
    assert.equal(isModelErrorKind("internal"), false);
});

test("progressMatchesMode matches managed languages and custom folders", () => {
    assert.equal(
        progressMatchesMode({ kind: "managed", language: "ru" }, "ru"),
        true,
    );
    assert.equal(
        progressMatchesMode({ kind: "managed", language: "ru" }, "en"),
        false,
    );
    assert.equal(
        progressMatchesMode({ kind: "custom", path: "/models/a" }, "custom"),
        true,
    );
    assert.equal(
        progressMatchesMode({ kind: "custom", path: "/models/a" }, "en"),
        false,
    );
});

test("deriveModelCardState shows ready state with version for active managed model", () => {
    const state = deriveModelCardState({
        activeMode: "en",
        savedMode: "en",
        draftModel: null,
        savedModelPath: "/models/en",
        runtime: readyRuntime,
        activeProgress: null,
        cachedLanguages: [cachedEn],
        applyError: null,
    });
    assert.deepEqual(state, {
        kind: "ready",
        isCustom: false,
        modelName: "Nemotron Speech Streaming 0.6B (160ms INT8)",
        version: "2026-01",
    });
});

test("deriveModelCardState distinguishes cached vs uncached managed pending switches", () => {
    const uncached = deriveModelCardState({
        activeMode: "ru",
        savedMode: "en",
        draftModel: { kind: "managed", language: "ru" },
        savedModelPath: "/models/en",
        runtime: readyRuntime,
        activeProgress: null,
        cachedLanguages: [cachedEn],
        applyError: null,
    });
    assert.deepEqual(uncached, {
        kind: "pending_managed",
        language: "ru",
        cached: null,
    });

    const cached = deriveModelCardState({
        activeMode: "ru",
        savedMode: "en",
        draftModel: { kind: "managed", language: "ru" },
        savedModelPath: "/models/en",
        runtime: readyRuntime,
        activeProgress: null,
        cachedLanguages: [cachedEn, cachedRu],
        applyError: null,
    });
    assert.deepEqual(cached, {
        kind: "pending_managed",
        language: "ru",
        cached: cachedRu,
    });
});

test("deriveModelCardState prioritizes apply progress over pending and error states", () => {
    const downloading: ModelProgress = {
        origin: "apply",
        target: { kind: "managed", language: "ru" },
        stage: "downloading",
        model_name: "T-One Russian CTC",
        downloaded_bytes: 19293798,
        total_bytes: 46137344,
        completed_files: 1,
        total_files: 3,
    };
    const state = deriveModelCardState({
        activeMode: "ru",
        savedMode: "en",
        draftModel: { kind: "managed", language: "ru" },
        savedModelPath: "/models/en",
        runtime: readyRuntime,
        activeProgress: downloading,
        cachedLanguages: [cachedEn],
        applyError: { kind: "download", details: "stale error" },
    });
    assert.deepEqual(state, {
        kind: "progress",
        stage: "downloading",
        indeterminate: false,
        percent: 42,
        downloadedBytes: 19293798,
        totalBytes: 46137344,
        modelName: "T-One Russian CTC",
        language: "ru",
    });
});

test("deriveModelCardState handles startup progress and isolates it from another draft tab", () => {
    const startupProgress: ModelProgress = {
        origin: "startup",
        target: { kind: "managed", language: "en" },
        stage: "installing",
        model_name: "Nemotron Speech Streaming 0.6B (160ms INT8)",
        downloaded_bytes: 65,
        total_bytes: 100,
        completed_files: 2,
        total_files: 4,
    };

    const onEn = deriveModelCardState({
        activeMode: "en",
        savedMode: "en",
        draftModel: null,
        savedModelPath: "",
        runtime: { ...readyRuntime, status: "downloading", model_name: "" },
        activeProgress: startupProgress,
        cachedLanguages: [],
        applyError: null,
    });
    assert.equal(onEn.kind, "progress");
    if (onEn.kind === "progress") {
        assert.equal(onEn.stage, "installing");
        assert.equal(onEn.percent, 65);
    }

    const onRuDraft = deriveModelCardState({
        activeMode: "ru",
        savedMode: "en",
        draftModel: { kind: "managed", language: "ru" },
        savedModelPath: "",
        runtime: { ...readyRuntime, status: "downloading", model_name: "" },
        activeProgress: startupProgress,
        cachedLanguages: [],
        applyError: null,
    });
    assert.equal(onRuDraft.kind, "pending_managed");
});

test("deriveModelCardState falls back to indeterminate progress when runtime is downloading without progress event", () => {
    const state = deriveModelCardState({
        activeMode: "en",
        savedMode: "en",
        draftModel: null,
        savedModelPath: "",
        runtime: {
            status: "downloading",
            provider: "",
            model_name: "",
            model_version: "",
            model_id: "",
            reason: "",
        },
        activeProgress: null,
        cachedLanguages: [],
        applyError: null,
    });
    assert.deepEqual(state, {
        kind: "progress",
        stage: "downloading",
        indeterminate: true,
        percent: null,
        downloadedBytes: 0,
        totalBytes: 0,
        modelName: "",
        language: "en",
    });
});

test("deriveModelCardState handles custom empty, pending, apply model errors, and runtime unavailable", () => {
    assert.deepEqual(
        deriveModelCardState({
            activeMode: "custom",
            savedMode: "en",
            draftModel: null,
            savedModelPath: "/models/en",
            runtime: readyRuntime,
            activeProgress: null,
            cachedLanguages: [cachedEn],
            applyError: null,
        }),
        { kind: "custom_unselected" },
    );

    assert.deepEqual(
        deriveModelCardState({
            activeMode: "custom",
            savedMode: "en",
            draftModel: { kind: "custom", path: "/models/ru-zipformer" },
            savedModelPath: "/models/en",
            runtime: readyRuntime,
            activeProgress: null,
            cachedLanguages: [cachedEn],
            applyError: null,
        }),
        { kind: "pending_custom", filename: "ru-zipformer" },
    );

    assert.deepEqual(
        deriveModelCardState({
            activeMode: "ru",
            savedMode: "en",
            draftModel: { kind: "managed", language: "ru" },
            savedModelPath: "/models/en",
            runtime: readyRuntime,
            activeProgress: null,
            cachedLanguages: [cachedEn],
            applyError: { kind: "download", details: "connection reset" },
        }),
        {
            kind: "error",
            source: "apply",
            errorKind: "download",
            details: "connection reset",
            language: "ru",
        },
    );

    assert.deepEqual(
        deriveModelCardState({
            activeMode: "en",
            savedMode: "en",
            draftModel: null,
            savedModelPath: "",
            runtime: {
                ...readyRuntime,
                status: "unavailable",
                reason: "catalog offline",
            },
            activeProgress: null,
            cachedLanguages: [],
            applyError: null,
        }),
        {
            kind: "error",
            source: "runtime",
            errorKind: null,
            details: "catalog offline",
            language: "en",
        },
    );
});
