import { test } from "vitest";
import assert from "node:assert/strict";
import { resolveOverlayCaption } from "$lib/overlay/caption-display.js";
import type {
    TranscriptSegment_Serialize as TranscriptSegment,
    TranslationConfig_Serialize as TranslationConfig,
} from "$lib/bindings";

function makeSegment(
    text: string,
    options: {
        is_final?: boolean;
        translated?: string | null;
    } = {},
): TranscriptSegment {
    return {
        id: "seg-1",
        index: 0,
        items: text
            ? [
                  {
                      index: 0,
                      start_time: 0,
                      end_time: 1000,
                      text,
                      detected_language: "en",
                  },
              ]
            : [],
        is_final: options.is_final ?? false,
        translation: options.translated
            ? {
                  text: options.translated,
                  source_language: "eng",
                  target_language: "rus",
                  model_id: "mozilla-v3.0-eng-rus",
              }
            : null,
    };
}

const offConfig: TranslationConfig = {
    target_language: null,
    overlay_mode: "bilingual_stacked",
    timing_mode: "live_partials",
};

const bilingualConfig: TranslationConfig = {
    target_language: "rus",
    overlay_mode: "bilingual_stacked",
    timing_mode: "live_partials",
};

const translatedOnlyLive: TranslationConfig = {
    target_language: "rus",
    overlay_mode: "translated_only",
    timing_mode: "live_partials",
};

const translatedOnlyFinalized: TranslationConfig = {
    target_language: "rus",
    overlay_mode: "translated_only",
    timing_mode: "finalized_only",
};

test("off mode always shows original only even if segment carries a translation", () => {
    const result = resolveOverlayCaption({
        segment: makeSegment("Hello world", { translated: "Привет мир" }),
        translationConfig: offConfig,
    });
    assert.deepEqual(result, { primary: "Hello world", secondary: "" });
});

test("bilingual_stacked puts original on top (primary) and translation below (secondary)", () => {
    const result = resolveOverlayCaption({
        segment: makeSegment("Hello world", { translated: "Привет мир" }),
        translationConfig: bilingualConfig,
        translationReady: true,
    });
    assert.deepEqual(result, {
        primary: "Hello world",
        secondary: "Привет мир",
    });
});

test("bilingual_stacked keeps original visible when translation is absent", () => {
    const result = resolveOverlayCaption({
        segment: makeSegment("Hello world", { translated: null }),
        translationConfig: bilingualConfig,
        translationReady: false,
    });
    assert.deepEqual(result, { primary: "Hello world", secondary: "" });
});

test("translated_only shows translated text when available and falls back to original when missing", () => {
    assert.deepEqual(
        resolveOverlayCaption({
            segment: makeSegment("Hello world", { translated: "Привет мир" }),
            translationConfig: translatedOnlyLive,
            translationReady: true,
        }),
        { primary: "Привет мир", secondary: "" },
    );
    assert.deepEqual(
        resolveOverlayCaption({
            segment: makeSegment("Hello world", { translated: null }),
            translationConfig: translatedOnlyLive,
            translationReady: false,
        }),
        { primary: "Hello world", secondary: "" },
    );
});

test("translated_only in finalized_only holds previous translated caption while partial is in flight", () => {
    assert.deepEqual(
        resolveOverlayCaption({
            segment: makeSegment("Still speaking", {
                is_final: false,
                translated: null,
            }),
            translationConfig: translatedOnlyFinalized,
            translationReady: true,
            previousTranslated: "Предыдущая фраза",
        }),
        { primary: "Предыдущая фраза", secondary: "" },
    );

    // Once translation is unavailable (e.g. model missing/paused), fall back to original immediately.
    assert.deepEqual(
        resolveOverlayCaption({
            segment: makeSegment("Still speaking", {
                is_final: false,
                translated: null,
            }),
            translationConfig: translatedOnlyFinalized,
            translationReady: false,
            previousTranslated: "Предыдущая фраза",
        }),
        { primary: "Still speaking", secondary: "" },
    );
});

test("empty segment renders nothing", () => {
    assert.deepEqual(
        resolveOverlayCaption({
            segment: makeSegment(""),
            translationConfig: bilingualConfig,
        }),
        { primary: "", secondary: "" },
    );
});
