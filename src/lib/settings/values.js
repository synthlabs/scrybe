/** @typedef {import('../bindings').SettingsValues_Serialize} Values */
/** @typedef {import('../bindings').SegmentationConfig_Serialize} SegmentationConfig */
/** @typedef {'responsive' | 'balanced' | 'relaxed'} SegmentationPresetId */

/** @type {Record<SegmentationPresetId, SegmentationConfig>} */
export const SEGMENTATION_PRESETS = {
    responsive: {
        break_on_sentences: true,
        pause_ms: 700,
        max_segment_s: 20,
        max_segment_words: 0,
    },
    balanced: {
        break_on_sentences: true,
        pause_ms: 1000,
        max_segment_s: 45,
        max_segment_words: 0,
    },
    relaxed: {
        break_on_sentences: true,
        pause_ms: 1800,
        max_segment_s: 60,
        max_segment_words: 0,
    },
};

/** @param {SegmentationConfig} config @returns {SegmentationPresetId | 'custom'} */
export function matchingSegmentationPreset(config) {
    for (const [id, preset] of Object.entries(SEGMENTATION_PRESETS)) {
        if (sameValues(config, preset)) {
            return /** @type {SegmentationPresetId} */ (id);
        }
    }
    return "custom";
}

/** @param {Values} state */
export function settingsValues(state) {
    return structuredClone({
        current_device: state.current_device,
        segmentation: state.segmentation,
        transcription_settings: state.transcription_settings,
        translation: state.translation,
    });
}

/** @param {unknown} a @param {unknown} b @returns {boolean} */
export function sameValues(a, b) {
    if (a === b) return true;
    if (!a || !b || typeof a !== "object" || typeof b !== "object")
        return false;
    const keys = Object.keys(a);
    return (
        keys.length === Object.keys(b).length &&
        keys.every((key) =>
            sameValues(Reflect.get(a, key), Reflect.get(b, key)),
        )
    );
}

/** @template {object} T @param {T} draft @param {T} baseline @param {T} saved @returns {T} */
function mergeFields(draft, baseline, saved) {
    const next = structuredClone(saved);
    for (const field of Object.keys(draft)) {
        const key = /** @type {keyof T} */ (field);
        if (!sameValues(draft[key], baseline[key]))
            next[key] = structuredClone(draft[key]);
    }
    return next;
}

/** @param {Values} draft @param {Values} baseline @param {Values} saved @returns {Values} */
export function reconcileValues(draft, baseline, saved) {
    const mergedStreaming = mergeFields(
        draft.transcription_settings,
        baseline.transcription_settings,
        saved.transcription_settings,
    );
    return {
        ...mergeFields(draft, baseline, saved),
        segmentation: mergeFields(
            draft.segmentation,
            baseline.segmentation,
            saved.segmentation,
        ),
        transcription_settings: {
            ...mergedStreaming,
            endpoint: mergeFields(
                draft.transcription_settings.endpoint,
                baseline.transcription_settings.endpoint,
                saved.transcription_settings.endpoint,
            ),
        },
        translation: mergeFields(
            draft.translation,
            baseline.translation,
            saved.translation,
        ),
    };
}

/** @param {Values} draft @param {Values} defaults @returns {Values} */
export function resetAdvanced(draft, defaults) {
    return {
        ...structuredClone(draft),
        segmentation: structuredClone(defaults.segmentation),
        transcription_settings: structuredClone(
            defaults.transcription_settings,
        ),
    };
}

/** @param {string} query @param {...string} terms */
export function matchesSettings(query, ...terms) {
    const words = query.trim().toLocaleLowerCase().split(/\s+/).filter(Boolean);
    const text = terms.filter(Boolean).join(" ").toLocaleLowerCase();
    return words.every((word) => text.includes(word));
}

/** @param {string} path */
export function modelFilename(path) {
    return (
        path
            .replace(/[\\/]+$/, "")
            .split(/[\\/]/)
            .at(-1) || ""
    );
}
