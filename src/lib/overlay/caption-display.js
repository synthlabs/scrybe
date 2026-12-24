/**
 * @typedef {import('../bindings').TranscriptSegment_Serialize} TranscriptSegment
 * @typedef {import('../bindings').TranslationConfig_Serialize} TranslationConfig
 */

/**
 * Resolve the primary (top, full-size) and secondary (bottom, smaller/muted)
 * caption lines for the OBS overlay.
 *
 * Translations are accessories to the original:
 * - Off (`target_language === null`): original only.
 * - `bilingual_stacked` (default when enabled): original on top in primary style,
 *   translation smaller/muted below.
 * - `translated_only` (explicit opt-in): translated text only, falling back to
 *   original if translation is missing/unavailable (while holding the last
 *   finalized translation in `finalized_only` mode until the next segment finishes).
 *
 * @param {{
 *   segment: TranscriptSegment | undefined,
 *   translationConfig: TranslationConfig,
 *   translationReady?: boolean,
 *   previousTranslated?: string,
 * }} options
 * @returns {{ primary: string, secondary: string }}
 */
export function resolveOverlayCaption({
    segment,
    translationConfig,
    translationReady = false,
    previousTranslated = "",
}) {
    const original = segment?.items?.length
        ? segment.items
              .map((item) => item.text)
              .join("")
              .trim()
        : "";
    if (!original) {
        return { primary: "", secondary: "" };
    }

    if (!translationConfig?.target_language) {
        return { primary: original, secondary: "" };
    }

    const translated = segment?.translation?.text?.trim() ?? "";

    if (translationConfig.overlay_mode === "translated_only") {
        if (translated) {
            return { primary: translated, secondary: "" };
        }
        if (
            translationConfig.timing_mode === "finalized_only" &&
            translationReady &&
            !segment?.is_final &&
            previousTranslated.trim()
        ) {
            return { primary: previousTranslated.trim(), secondary: "" };
        }
        return { primary: original, secondary: "" };
    }

    // Default enabled mode: bilingual_stacked (Original on top, Translation below).
    return {
        primary: original,
        secondary: translated,
    };
}
