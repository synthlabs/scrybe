import type {
    InternalState_Serialize as InternalState,
    AppState_Serialize as AppState,
    GateTelemetryState_Serialize as GateTelemetryState,
    AudioMetricsState_Serialize as AudioMetricsState,
} from "./bindings";
import { DEFAULT_OVERLAY_CONFIG } from "./overlay/layout-math.js";

// These mirror the Rust `Default` impls in src-tauri/src/types.rs and
// rust/core/src/asr.rs. They MUST stay in sync - if a sync() ever fires
// before SyncedState receives the backend's emit response, the frontend's
// snapshot is what gets persisted to disk, so zero placeholders would corrupt
// real persisted state.
export let DefaultAppState: AppState = {
    current_device: {
        name: "default",
        id: "",
    },
    audio_format: {
        name: "",
        id: "",
    },
    model_source: {
        kind: "managed",
        language: "en",
    },
    model_path: "",
    segmentation: {
        break_on_sentences: true,
        pause_ms: 1000,
        max_segment_s: 45,
        max_segment_words: 0,
    },
    sidebar_open: true,
    overlay_config: {
        canvas: { ...DEFAULT_OVERLAY_CONFIG.canvas },
        layout: { ...DEFAULT_OVERLAY_CONFIG.layout },
        style: { ...DEFAULT_OVERLAY_CONFIG.style },
        clear_after_s: DEFAULT_OVERLAY_CONFIG.clear_after_s,
    },
    home_right_rail: {
        open: false,
        session: true,
        audio_metrics: false,
        gate: false,
    },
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
    translation: {
        target_language: null,
        overlay_mode: "bilingual_stacked",
        timing_mode: "live_partials",
    },
};

export let DefaultInternalState: InternalState = {
    transcribe_running: false,
    transcribe_starting: false,
    active_transcription_run_id: null,
    audio_step_size: 80,
    version: "",
    name: "",
    asr_runtime: {
        status: "unconfigured",
        provider: "",
        model_name: "",
        model_version: "",
        model_id: "",
        reason: "",
    },
    translation_runtime: {
        status: "disabled",
        source_language: null,
        target_language: null,
        model_name: "",
        model_version: "",
        model_id: "",
        reason: "",
    },
};

export let DefaultGateTelemetryState: GateTelemetryState = {
    entries: [],
};

export let DefaultAudioMetricsState: AudioMetricsState = {
    segment_sample_len: 0,
    input_rms: 0,
    last_inference_ms: 0,
    inference_sample_count: 0,
    inference_std_dev_ms: 0,
    inference_p90_ms: 0,
    inference_p95_ms: 0,
    inference_p99_ms: 0,
    gate_total_evaluations: 0,
    gate_total_emits: 0,
    gate_emit_rate: 0,
};
