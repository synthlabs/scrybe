use std::{env, path::PathBuf, process, time::Instant};

use clap::Parser;
use scrybe_core::{
    asr::{
        EndpointRules, SherpaStreamingEngine, StreamingConfig, TranscriptItem, DEFAULT_CHUNK_MS,
        DEFAULT_NUM_THREADS, DEFAULT_PRIME_SILENCE_MS,
    },
    audio::ASR_SAMPLE_RATE,
    metrics::nearest_rank_percentile,
    segments::{
        RolloverReason, SegmentAccumulator, SegmentEmissionDecision, SegmentEmissionGate,
        SegmentationConfig, StreamSegmenter, DEFAULT_MAX_SEGMENT_S, DEFAULT_PAUSE_MS,
    },
    validation::{
        compare_transcript, load_wav_fixture, normalize_transcript, read_expected, write_json,
        AudioMetadata, TranscriptComparison,
    },
};
use serde::Serialize;

#[derive(Debug, Parser)]
#[command(
    about = "Run streaming sherpa-onnx transcription on a WAV fixture and emit benchmark metrics"
)]
struct Args {
    #[arg(long)]
    model: Option<PathBuf>,

    #[arg(long)]
    audio: PathBuf,

    #[arg(long)]
    expected: Option<PathBuf>,

    #[arg(long)]
    output: Option<PathBuf>,

    #[arg(long, default_value_t = DEFAULT_CHUNK_MS)]
    chunk_ms: u32,

    #[arg(long, default_value_t = DEFAULT_PRIME_SILENCE_MS)]
    prime_silence_ms: u32,

    #[arg(long, default_value_t = DEFAULT_NUM_THREADS)]
    threads: i32,

    #[arg(long, default_value = "cpu")]
    provider: String,

    #[arg(long, default_value_t = false)]
    disable_endpoint: bool,

    #[arg(long, default_value_t = 2.4)]
    endpoint_rule1_s: f32,

    #[arg(long, default_value_t = 1.2)]
    endpoint_rule2_s: f32,

    #[arg(long, default_value_t = 20.0)]
    endpoint_rule3_s: f32,

    #[arg(long, default_value_t = false)]
    disable_sentence_breaks: bool,

    #[arg(long, default_value_t = DEFAULT_PAUSE_MS)]
    pause_ms: u32,

    #[arg(long, default_value_t = DEFAULT_MAX_SEGMENT_S)]
    max_segment_s: u32,

    #[arg(long, default_value_t = 0)]
    max_segment_words: u32,
}

#[derive(Debug, Serialize)]
struct StreamingBenchmarkReport {
    audio: AudioMetadata,
    pack_name: String,
    pack_sample_rate: u32,
    config: StreamingConfig,
    segmentation: SegmentationConfig,
    max_segment_s: u32,
    load_ms: f64,
    total_compute_ms: f64,
    rtf: f64,
    step_count: usize,
    mean_step_ms: f64,
    p50_step_ms: f64,
    p95_step_ms: f64,
    p99_step_ms: f64,
    ttft_audio_ms: Option<u64>,
    ttft_wall_ms: Option<f64>,
    backward_revisions: u64,
    backward_revisions_per_min: f64,
    drastic_revisions: u64,
    gate_evaluations: u64,
    gate_emits: u64,
    sentence_rollovers: u64,
    pause_rollovers: u64,
    soft_cap_rollovers: u64,
    stream_resets: u64,
    items: Vec<TranscriptItem>,
    segments: Vec<String>,
    text: String,
    normalized_text: String,
    comparison: Option<TranscriptComparison>,
}

fn main() {
    if let Err(err) = run() {
        eprintln!("{err:?}");
        process::exit(1);
    }
}

fn run() -> Result<(), anyhow::Error> {
    let args = Args::parse();
    let model = args
        .model
        .or_else(|| env::var_os("SCRYBE_TEST_MODEL").map(PathBuf::from))
        .ok_or_else(|| {
            anyhow::anyhow!("missing --model or SCRYBE_TEST_MODEL for sherpa-onnx fixture run")
        })?;

    let expected = match args.expected.as_ref() {
        Some(path) => Some(read_expected(path)?),
        None => None,
    };

    let audio = load_wav_fixture(&args.audio)?;
    let config = StreamingConfig {
        chunk_ms: args.chunk_ms.max(20),
        num_threads: args.threads.max(1),
        provider: args.provider.clone(),
        prime_silence_ms: args.prime_silence_ms,
        endpoint: EndpointRules {
            enabled: !args.disable_endpoint,
            rule1_min_trailing_silence: args.endpoint_rule1_s,
            rule2_min_trailing_silence: args.endpoint_rule2_s,
            rule3_min_utterance_length: args.endpoint_rule3_s,
        },
    };
    let segmentation = SegmentationConfig {
        break_on_sentences: !args.disable_sentence_breaks,
        pause_ms: args.pause_ms,
        max_segment_s: args.max_segment_s,
        max_segment_words: args.max_segment_words,
    };

    let load_started = Instant::now();
    let mut engine = SherpaStreamingEngine::from_dir(&model, config.clone())?;
    let load_ms = load_started.elapsed().as_secs_f64() * 1000.0;

    let chunk_samples = ((config.chunk_ms as usize) * (ASR_SAMPLE_RATE as usize) / 1000).max(1);

    let mut accumulator = SegmentAccumulator::new("seg-0");
    let mut gate = SegmentEmissionGate::new();
    let mut segmenter = StreamSegmenter::new(segmentation.clone(), ASR_SAMPLE_RATE);

    let mut step_timings_ms: Vec<f64> = Vec::new();
    let mut total_compute_ms = 0.0_f64;
    let mut ttft_audio_ms: Option<u64> = None;
    let mut ttft_wall_ms: Option<f64> = None;
    let mut backward_revisions = 0_u64;
    let mut drastic_revisions = 0_u64;
    let mut gate_evaluations = 0_u64;
    let mut gate_emits = 0_u64;
    let mut sentence_rollovers = 0_u64;
    let mut pause_rollovers = 0_u64;
    let mut soft_cap_rollovers = 0_u64;
    let mut stream_resets = 0_u64;

    let mut segment_counter = 0_u64;
    let mut last_segment_norm = String::new();
    let mut current_segment_text = String::new();
    let mut current_segment_start_ms = 0_i64;
    let mut finalized_segments: Vec<String> = Vec::new();
    let mut finalized_items: Vec<TranscriptItem> = Vec::new();
    let pack_language = engine.pack().language.clone();

    let mut record_rollover = |reason: RolloverReason| match reason {
        RolloverReason::Sentence => sentence_rollovers += 1,
        RolloverReason::Pause => pause_rollovers += 1,
        RolloverReason::SoftCap => soft_cap_rollovers += 1,
    };

    for chunk in audio.samples.chunks(chunk_samples) {
        let step = engine
            .accept_samples(chunk, ASR_SAMPLE_RATE, None)?
            .expect("non-cancellable benchmark cannot be cancelled");
        total_compute_ms += step.inference_ms;
        step_timings_ms.push(step.inference_ms);

        let seg_output = segmenter.push_step(&step.text, chunk.len());

        for update in seg_output.updates {
            if ttft_audio_ms.is_none() && !update.text.is_empty() {
                ttft_audio_ms = Some(update.end_ms.max(0) as u64);
                ttft_wall_ms = Some(total_compute_ms);
            }

            let candidate_norm = normalize_transcript(&update.text);
            if !last_segment_norm.is_empty()
                && !candidate_norm.is_empty()
                && !candidate_norm.starts_with(&last_segment_norm)
            {
                backward_revisions += 1;
            }
            if !candidate_norm.is_empty() {
                last_segment_norm = candidate_norm;
            }
            current_segment_text = update.text.clone();
            current_segment_start_ms = update.start_ms;

            let candidate = accumulator.replace_items(vec![TranscriptItem {
                index: segment_counter,
                start_time: update.start_ms,
                end_time: update.end_ms,
                text: update.text.clone(),
                detected_language: step.detected_language.clone(),
            }]);
            let evaluation = gate.evaluate(candidate);
            gate_evaluations += 1;
            if evaluation.telemetry.is_drastic == Some(true) {
                drastic_revisions += 1;
            }
            if matches!(evaluation.decision, SegmentEmissionDecision::Emit(_)) {
                gate_emits += 1;
            }

            if let Some(reason) = update.rollover_after {
                let text = std::mem::take(&mut current_segment_text);
                finalized_items.push(TranscriptItem {
                    index: segment_counter,
                    start_time: update.start_ms,
                    end_time: update.end_ms,
                    text: text.clone(),
                    detected_language: pack_language.clone(),
                });
                finalized_segments.push(text);
                record_rollover(reason);
                segment_counter += 1;
                last_segment_norm.clear();
                let next_segment = accumulator.rollover_now(format!("seg-{segment_counter}"));
                gate.reset_with_emitted(&next_segment);
            }
        }

        if let Some(reason) = seg_output.rollover_without_emit {
            if !current_segment_text.is_empty() {
                let text = std::mem::take(&mut current_segment_text);
                finalized_items.push(TranscriptItem {
                    index: segment_counter,
                    start_time: current_segment_start_ms,
                    end_time: segmenter.elapsed_audio_ms(),
                    text: text.clone(),
                    detected_language: pack_language.clone(),
                });
                finalized_segments.push(text);
            }
            record_rollover(reason);
            segment_counter += 1;
            last_segment_norm.clear();
            let next_segment = accumulator.rollover_now(format!("seg-{segment_counter}"));
            gate.reset_with_emitted(&next_segment);
        }

        if seg_output.reset_stream {
            engine.reset_stream();
            stream_resets += 1;
        }
    }

    let final_step = engine
        .finish_and_flush(None)?
        .expect("non-cancellable benchmark cannot be cancelled");
    total_compute_ms += final_step.inference_ms;
    let final_seg = segmenter.push_step(&final_step.text, 0);
    for update in final_seg.updates {
        current_segment_text = update.text.clone();
        current_segment_start_ms = update.start_ms;
        if let Some(reason) = update.rollover_after {
            let text = std::mem::take(&mut current_segment_text);
            finalized_items.push(TranscriptItem {
                index: segment_counter,
                start_time: update.start_ms,
                end_time: audio.metadata.duration_ms as i64,
                text: text.clone(),
                detected_language: pack_language.clone(),
            });
            finalized_segments.push(text);
            record_rollover(reason);
            segment_counter += 1;
        }
    }
    if !current_segment_text.is_empty() {
        finalized_items.push(TranscriptItem {
            index: segment_counter,
            start_time: current_segment_start_ms,
            end_time: audio.metadata.duration_ms as i64,
            text: current_segment_text.clone(),
            detected_language: pack_language.clone(),
        });
        finalized_segments.push(current_segment_text);
    }

    let full_text = finalized_segments.join(" ");
    let normalized_text = normalize_transcript(&full_text);
    let audio_seconds = audio.metadata.duration_ms as f64 / 1000.0;
    let rtf = if audio_seconds > 0.0 {
        (total_compute_ms / 1000.0) / audio_seconds
    } else {
        0.0
    };
    let backward_revisions_per_min = if audio_seconds > 0.0 {
        (backward_revisions as f64) * 60.0 / audio_seconds
    } else {
        0.0
    };
    let mean_step_ms = if step_timings_ms.is_empty() {
        0.0
    } else {
        step_timings_ms.iter().sum::<f64>() / step_timings_ms.len() as f64
    };
    let comparison = expected.as_ref().map(|exp| {
        compare_transcript(
            &normalized_text,
            finalized_segments
                .len()
                .max(usize::from(!full_text.is_empty())),
            exp,
        )
    });
    let passed = comparison.as_ref().map(|cmp| cmp.passed).unwrap_or(true);

    let report = StreamingBenchmarkReport {
        audio: audio.metadata,
        pack_name: engine.pack().name.clone(),
        pack_sample_rate: engine.sample_rate(),
        config,
        segmentation,
        max_segment_s: args.max_segment_s,
        load_ms,
        total_compute_ms,
        rtf,
        step_count: step_timings_ms.len(),
        mean_step_ms,
        p50_step_ms: nearest_rank_percentile(&step_timings_ms, 0.50),
        p95_step_ms: nearest_rank_percentile(&step_timings_ms, 0.95),
        p99_step_ms: nearest_rank_percentile(&step_timings_ms, 0.99),
        ttft_audio_ms,
        ttft_wall_ms,
        backward_revisions,
        backward_revisions_per_min,
        drastic_revisions,
        gate_evaluations,
        gate_emits,
        sentence_rollovers,
        pause_rollovers,
        soft_cap_rollovers,
        stream_resets,
        items: finalized_items,
        segments: finalized_segments,
        text: full_text,
        normalized_text,
        comparison,
    };

    match args.output.as_ref() {
        Some(path) => write_json(path, &report)?,
        None => println!("{}", serde_json::to_string_pretty(&report)?),
    }

    if passed {
        Ok(())
    } else {
        Err(anyhow::anyhow!(
            "streaming fixture did not meet expected thresholds"
        ))
    }
}
