import { test } from "vitest";
import assert from "node:assert/strict";
import type { SettingsValues_Serialize as SettingsValues } from "$lib/bindings";
import {
    settingsValues,
    sameValues,
    reconcileValues,
    resetAdvanced,
    matchesSettings,
    modelFilename,
} from "$lib/settings/values.js";

const defaults: SettingsValues = {
    current_device: { id: "", name: "default" },
    audio_segment_size: 30,
    transcription_settings: {
        chunk_ms: 160,
        num_threads: 4,
        provider: "cpu",
        prime_silence_ms: 160,
        endpoint: {
            enabled: true,
            rule1_min_trailing_silence: 2.4,
            rule2_min_trailing_silence: 1.2,
            rule3_min_utterance_length: 20.0,
        },
    },
};

test("settings drafts isolate values and omit unrelated app preferences", () => {
    const state = {
        ...structuredClone(defaults),
        sidebar_open: false,
        model_source: { kind: "managed", language: "en" },
        model_path: "/models/nemotron-160ms",
    };
    const draft = settingsValues(state);
    draft.transcription_settings.num_threads = 2;
    assert.equal(state.transcription_settings.num_threads, 4);
    assert.equal("sidebar_open" in draft, false);
    assert.equal("model_source" in draft, false);
    assert.equal("model_path" in draft, false);
});
test("reconciliation adopts untouched changes while retaining individual edits", () => {
    const draft = structuredClone(defaults),
        saved = structuredClone(defaults);
    draft.audio_segment_size = 22;
    draft.transcription_settings.num_threads = 2;
    saved.current_device = { id: "mic", name: "Microphone" };
    saved.transcription_settings.endpoint.rule2_min_trailing_silence = 1.8;
    const next = reconcileValues(draft, defaults, saved);
    assert.equal(next.audio_segment_size, 22);
    assert.deepEqual(next.current_device, saved.current_device);
    assert.equal(next.transcription_settings.num_threads, 2);
    assert.equal(
        next.transcription_settings.endpoint.rule2_min_trailing_silence,
        1.8,
    );
});
test("audio device identities reconcile as a unit", () => {
    const draft = structuredClone(defaults),
        saved = structuredClone(defaults);
    draft.current_device = { id: "draft", name: "Draft microphone" };
    saved.current_device = { id: "saved", name: "Saved microphone" };
    assert.deepEqual(
        reconcileValues(draft, defaults, saved).current_device,
        draft.current_device,
    );
});
test("reset restores advanced defaults but keeps the draft input", () => {
    const draft = structuredClone(defaults);
    draft.current_device = { id: "mic", name: "Microphone" };
    draft.audio_segment_size = 42;
    draft.transcription_settings.num_threads = 8;
    const next = resetAdvanced(draft, defaults);
    assert.deepEqual(next.current_device, draft.current_device);
    assert.equal(next.audio_segment_size, 30);
    assert.deepEqual(
        next.transcription_settings,
        defaults.transcription_settings,
    );
    assert.equal(draft.audio_segment_size, 42);
});
test("search matches all words across translated labels and technical aliases", () => {
    assert(
        matchesSettings(
            "  MODEL folder ",
            "Model Pack",
            "Choose sherpa onnx folder",
        ),
    );
    assert(matchesSettings("модель", "Модель транскрипции"));
    assert(
        matchesSettings(
            "audio_segment_size",
            "Max segment length",
            "audio_segment_size",
        ),
    );
    assert(!matchesSettings("translation", "Model Pack", "model_path"));
    assert(matchesSettings(" ", "anything"));
});
test("comparisons are independent of key order and paths cover both platforms", () => {
    assert(sameValues({ a: { c: 2, b: 1 } }, { a: { b: 1, c: 2 } }));
    assert(!sameValues({ a: true }, { a: false }));
    assert.equal(
        modelFilename("C:\\Models\\nemotron-0.6b-160ms\\"),
        "nemotron-0.6b-160ms",
    );
    assert.equal(
        modelFilename("/models/nemotron-0.6b-160ms"),
        "nemotron-0.6b-160ms",
    );
});
