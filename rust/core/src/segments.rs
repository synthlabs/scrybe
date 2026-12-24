use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tracing::debug;

use crate::{
    asr::{TranscriptItem, TranscriptSegment},
    validation::normalize_transcript,
};

const DRASTIC_MIN_OLD_WORDS: usize = 4;
const DRASTIC_SHRINK_RATIO: f32 = 0.60;
const DRASTIC_EDIT_RATIO: f32 = 0.50;
const DRASTIC_MIN_EDIT_WORDS: usize = 3;
const GATE_TELEMETRY_MAX_ENTRIES: usize = 50;

pub const DEFAULT_PAUSE_MS: u32 = 1_000;
pub const MIN_PAUSE_MS: u32 = 400;
pub const MAX_PAUSE_MS: u32 = 3_000;
pub const DEFAULT_MAX_SEGMENT_S: u32 = 45;
pub const MIN_MAX_SEGMENT_S: u32 = 10;
pub const MAX_MAX_SEGMENT_S: u32 = 90;
pub const MIN_MAX_SEGMENT_WORDS: u32 = 10;
pub const MAX_MAX_SEGMENT_WORDS: u32 = 80;
pub const MIN_SENTENCE_WORDS: usize = 3;
const IDLE_STREAM_RESET_S: u64 = 10;
const HARD_STREAM_RESET_MIN_S: u64 = 90;

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq, specta::Type)]
#[serde(default)]
pub struct SegmentationConfig {
    pub break_on_sentences: bool,
    pub pause_ms: u32,
    pub max_segment_s: u32,
    pub max_segment_words: u32,
}

impl Default for SegmentationConfig {
    fn default() -> Self {
        Self {
            break_on_sentences: true,
            pause_ms: DEFAULT_PAUSE_MS,
            max_segment_s: DEFAULT_MAX_SEGMENT_S,
            max_segment_words: 0,
        }
    }
}

impl SegmentationConfig {
    pub fn validate(&self) -> Result<(), &'static str> {
        if !(MIN_PAUSE_MS..=MAX_PAUSE_MS).contains(&self.pause_ms) {
            return Err("Pause break delay must be between 0.4 and 3.0 seconds.");
        }
        if !(MIN_MAX_SEGMENT_S..=MAX_MAX_SEGMENT_S).contains(&self.max_segment_s) {
            return Err("Max segment duration must be between 10 and 90 seconds.");
        }
        if self.max_segment_words != 0
            && !(MIN_MAX_SEGMENT_WORDS..=MAX_MAX_SEGMENT_WORDS).contains(&self.max_segment_words)
        {
            return Err("Max segment words must be off (0) or between 10 and 80.");
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RolloverReason {
    Sentence,
    Pause,
    SoftCap,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SegmenterUpdate {
    pub text: String,
    pub start_ms: i64,
    pub end_ms: i64,
    pub rollover_after: Option<RolloverReason>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct SegmenterStepOutput {
    pub updates: Vec<SegmenterUpdate>,
    pub rollover_without_emit: Option<RolloverReason>,
    pub reset_stream: bool,
}

#[derive(Debug, Clone)]
pub struct StreamSegmenter {
    config: SegmentationConfig,
    sample_rate: u64,
    committed_words: usize,
    last_active_text: String,
    silence_samples: u64,
    segment_samples: u64,
    stream_samples: u64,
    total_samples: u64,
    segment_start_ms: i64,
}

impl StreamSegmenter {
    pub fn new(config: SegmentationConfig, sample_rate: u32) -> Self {
        Self {
            config,
            sample_rate: u64::from(sample_rate.max(1)),
            committed_words: 0,
            last_active_text: String::new(),
            silence_samples: 0,
            segment_samples: 0,
            stream_samples: 0,
            total_samples: 0,
            segment_start_ms: 0,
        }
    }

    pub fn config(&self) -> &SegmentationConfig {
        &self.config
    }

    pub fn set_config(&mut self, config: SegmentationConfig) {
        self.config = config;
    }

    pub fn active_text(&self) -> &str {
        &self.last_active_text
    }

    pub fn segment_start_ms(&self) -> i64 {
        self.segment_start_ms
    }

    pub fn elapsed_audio_ms(&self) -> i64 {
        samples_to_ms(self.total_samples, self.sample_rate)
    }

    pub fn push_step(&mut self, cumulative_text: &str, samples_len: usize) -> SegmenterStepOutput {
        let samples = samples_len as u64;
        self.total_samples = self.total_samples.saturating_add(samples);
        self.stream_samples = self.stream_samples.saturating_add(samples);
        if !self.last_active_text.is_empty() {
            self.segment_samples = self.segment_samples.saturating_add(samples);
        }

        let elapsed_ms = self.elapsed_audio_ms();
        let all_words = split_words_with_spans(cumulative_text);
        let mut start_idx = self.committed_words;
        let mut output = SegmenterStepOutput::default();

        if start_idx >= all_words.len() {
            if !self.last_active_text.is_empty() {
                self.silence_samples = self.silence_samples.saturating_add(samples);
                if self.silence_samples >= self.pause_samples() {
                    self.complete_pause_rollover(elapsed_ms, &mut output);
                }
            } else if self.stream_samples >= IDLE_STREAM_RESET_S * self.sample_rate {
                output.reset_stream = true;
                self.stream_samples = 0;
                self.committed_words = 0;
            }
            return output;
        }

        if self.last_active_text.is_empty() {
            self.segment_start_ms = elapsed_ms;
            self.segment_samples = samples;
        }

        if self.config.break_on_sentences {
            while let Some(split_count) =
                find_sentence_split(&all_words[start_idx..], MIN_SENTENCE_WORDS)
            {
                let finalized = slice_words(cumulative_text, &all_words, start_idx, split_count);
                output.updates.push(SegmenterUpdate {
                    text: finalized.to_owned(),
                    start_ms: self.segment_start_ms,
                    end_ms: elapsed_ms,
                    rollover_after: Some(RolloverReason::Sentence),
                });
                start_idx += split_count;
                self.committed_words = start_idx;
                self.last_active_text.clear();
                self.silence_samples = 0;
                self.segment_samples = 0;
                self.segment_start_ms = elapsed_ms;
            }
        }

        let remaining_words = &all_words[start_idx..];
        let hit_time_cap = self.segment_samples >= self.max_segment_samples();
        let hit_word_cap = self.config.max_segment_words > 0
            && remaining_words.len() > self.config.max_segment_words as usize;

        if (hit_time_cap || hit_word_cap) && remaining_words.len() >= 2 {
            let hit_hard_stream_cap = self.stream_samples >= self.hard_stream_reset_samples();
            if hit_hard_stream_cap {
                let finalized = slice_words(
                    cumulative_text,
                    &all_words,
                    start_idx,
                    remaining_words.len(),
                );
                output.updates.push(SegmenterUpdate {
                    text: finalized.to_owned(),
                    start_ms: self.segment_start_ms,
                    end_ms: elapsed_ms,
                    rollover_after: Some(RolloverReason::SoftCap),
                });
                self.reset_stream_state(elapsed_ms);
                output.reset_stream = true;
                return output;
            }

            let split_count = find_soft_cap_split(remaining_words);
            let finalized = slice_words(cumulative_text, &all_words, start_idx, split_count);
            output.updates.push(SegmenterUpdate {
                text: finalized.to_owned(),
                start_ms: self.segment_start_ms,
                end_ms: elapsed_ms,
                rollover_after: Some(RolloverReason::SoftCap),
            });
            start_idx += split_count;
            self.committed_words = start_idx;
            self.last_active_text.clear();
            self.silence_samples = 0;
            self.segment_samples = 0;
            self.segment_start_ms = elapsed_ms;
        }

        let active_words = &all_words[start_idx..];
        let active_text = slice_words(cumulative_text, &all_words, start_idx, active_words.len());
        if active_text != self.last_active_text {
            self.last_active_text = active_text.to_owned();
            self.silence_samples = 0;
            output.updates.push(SegmenterUpdate {
                text: self.last_active_text.clone(),
                start_ms: self.segment_start_ms,
                end_ms: elapsed_ms,
                rollover_after: None,
            });
        } else if !self.last_active_text.is_empty() {
            self.silence_samples = self.silence_samples.saturating_add(samples);
            if self.silence_samples >= self.pause_samples() {
                self.complete_pause_rollover(elapsed_ms, &mut output);
            }
        }

        output
    }

    fn complete_pause_rollover(&mut self, elapsed_ms: i64, output: &mut SegmenterStepOutput) {
        output.rollover_without_emit = Some(RolloverReason::Pause);
        output.reset_stream = true;
        self.reset_stream_state(elapsed_ms);
    }

    fn reset_stream_state(&mut self, elapsed_ms: i64) {
        self.committed_words = 0;
        self.last_active_text.clear();
        self.silence_samples = 0;
        self.segment_samples = 0;
        self.stream_samples = 0;
        self.segment_start_ms = elapsed_ms;
    }

    fn pause_samples(&self) -> u64 {
        (u64::from(self.config.pause_ms) * self.sample_rate) / 1_000
    }

    fn max_segment_samples(&self) -> u64 {
        u64::from(self.config.max_segment_s) * self.sample_rate
    }

    fn hard_stream_reset_samples(&self) -> u64 {
        (u64::from(self.config.max_segment_s) * 2).max(HARD_STREAM_RESET_MIN_S) * self.sample_rate
    }
}

#[derive(Debug, Clone, Copy)]
struct WordSpan<'a> {
    text: &'a str,
    start: usize,
    end: usize,
}

fn split_words_with_spans(text: &str) -> Vec<WordSpan<'_>> {
    let mut spans = Vec::new();
    let mut start: Option<usize> = None;

    for (idx, ch) in text.char_indices() {
        if ch.is_whitespace() {
            if let Some(word_start) = start.take() {
                spans.push(WordSpan {
                    text: &text[word_start..idx],
                    start: word_start,
                    end: idx,
                });
            }
        } else if start.is_none() {
            start = Some(idx);
        }
    }

    if let Some(word_start) = start {
        spans.push(WordSpan {
            text: &text[word_start..],
            start: word_start,
            end: text.len(),
        });
    }

    spans
}

fn slice_words<'a>(
    full_text: &'a str,
    words: &[WordSpan<'a>],
    start_idx: usize,
    count: usize,
) -> &'a str {
    if count == 0 || start_idx >= words.len() {
        return "";
    }
    let end_idx = (start_idx + count).min(words.len()) - 1;
    &full_text[words[start_idx].start..words[end_idx].end]
}

fn find_sentence_split(words: &[WordSpan<'_>], min_words: usize) -> Option<usize> {
    if words.len() <= min_words {
        return None;
    }
    // Require at least one following word so decimals ($9.50) and live punctuation revisions settle.
    for i in min_words.saturating_sub(1)..words.len() - 1 {
        if is_sentence_boundary_word(words[i].text) {
            return Some(i + 1);
        }
    }
    None
}

fn trim_closing_delimiters(text: &str) -> &str {
    text.trim_end_matches(|ch: char| {
        ch.is_whitespace() || matches!(ch, '"' | '\'' | '”' | '’' | ')' | ']' | '»')
    })
}

fn trim_opening_delimiters(text: &str) -> &str {
    text.trim_start_matches(|ch: char| {
        ch.is_whitespace() || matches!(ch, '"' | '\'' | '“' | '‘' | '(' | '[' | '«')
    })
}

fn extract_terminal_punctuation(text: &str) -> Option<char> {
    let trimmed = trim_closing_delimiters(text);
    let last = trimmed.chars().next_back()?;
    matches!(last, '.' | '?' | '!' | '…').then_some(last)
}

fn is_sentence_boundary_word(word: &str) -> bool {
    let trimmed = trim_closing_delimiters(word);
    let Some(last) = trimmed.chars().next_back() else {
        return false;
    };

    match last {
        '?' | '!' | '…' => trimmed.chars().any(char::is_alphanumeric),
        '.' => {
            if trimmed.ends_with("..") {
                return false;
            }
            let stem = trim_opening_delimiters(&trimmed[..trimmed.len() - 1]);
            if stem.is_empty() || stem.contains('.') {
                return false;
            }
            if stem.chars().all(|ch| ch.is_ascii_digit()) {
                return false;
            }
            if stem.chars().count() == 1 {
                return false;
            }
            !is_common_abbreviation(stem)
        }
        _ => false,
    }
}

fn is_common_abbreviation(stem: &str) -> bool {
    let lower = stem.to_lowercase();
    matches!(
        lower.as_str(),
        "mr" | "mrs"
            | "ms"
            | "dr"
            | "prof"
            | "sr"
            | "jr"
            | "st"
            | "vs"
            | "etc"
            | "fig"
            | "no"
            | "vol"
            | "inc"
            | "ltd"
            | "co"
            | "corp"
            | "jan"
            | "feb"
            | "mar"
            | "apr"
            | "jun"
            | "jul"
            | "aug"
            | "sep"
            | "sept"
            | "oct"
            | "nov"
            | "dec"
            | "approx"
            | "dept"
            | "est"
            | "gov"
            | "gen"
            | "col"
            | "capt"
            | "lt"
            | "sgt"
            | "rev"
            | "hon"
            | "pres"
            | "др"
            | "пр"
            | "ул"
            | "кв"
            | "стр"
            | "рис"
            | "руб"
            | "коп"
            | "тыс"
            | "млн"
            | "млрд"
            | "см"
            | "им"
            | "обл"
            | "пос"
            | "дер"
    )
}

fn find_soft_cap_split(words: &[WordSpan<'_>]) -> usize {
    let max_split = words.len().saturating_sub(1);
    let min_clause_idx = words.len() / 2;

    for i in (min_clause_idx..max_split).rev() {
        let trimmed = trim_closing_delimiters(words[i].text);
        if trimmed
            .chars()
            .next_back()
            .is_some_and(|ch| matches!(ch, ',' | ';' | ':' | '—' | '–'))
        {
            return i + 1;
        }
    }

    max_split.max(1)
}

fn samples_to_ms(samples: u64, sample_rate: u64) -> i64 {
    ((samples as u128 * 1_000) / sample_rate.max(1) as u128) as i64
}

#[derive(Debug, Clone)]
pub struct SegmentAccumulator {
    current: TranscriptSegment,
}

impl SegmentAccumulator {
    pub fn new(initial_id: impl Into<String>) -> Self {
        Self {
            current: TranscriptSegment {
                id: initial_id.into(),
                index: 0,
                items: Vec::new(),
                is_final: false,
                translation: None,
            },
        }
    }

    pub fn current(&self) -> &TranscriptSegment {
        &self.current
    }

    pub fn replace_items(&mut self, items: Vec<TranscriptItem>) -> TranscriptSegment {
        self.current.items = items;
        self.current.clone()
    }

    pub fn rollover_now(&mut self, next_id: impl Into<String>) -> TranscriptSegment {
        self.current = TranscriptSegment {
            id: next_id.into(),
            index: self.current.index + 1,
            items: Vec::new(),
            is_final: false,
            translation: None,
        };

        self.current.clone()
    }
}

#[derive(Debug, Clone)]
pub struct SegmentEmissionGate {
    last_emitted: Option<EmissionSnapshot>,
    pending: Option<PendingCandidate>,
    next_sequence: u64,
}

#[derive(Debug, Clone)]
pub enum SegmentEmissionDecision {
    Emit(TranscriptSegment),
    Suppress(SegmentSuppressionReason),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
pub enum SegmentSuppressionReason {
    Empty,
    DuplicateNormalizedText,
    PendingDrasticChange,
}

#[derive(Debug, Clone)]
pub struct SegmentEmissionGateEvaluation {
    pub decision: SegmentEmissionDecision,
    pub telemetry: GateEvaluationTelemetryEntry,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize, specta::Type)]
pub enum SegmentEmissionDecisionKind {
    Emit,
    Suppress,
}

#[derive(Debug, Default, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
#[serde(default)]
pub struct GateTelemetryState {
    pub entries: Vec<GateEvaluationTelemetryEntry>,
}

impl GateTelemetryState {
    pub fn push(&mut self, entry: GateEvaluationTelemetryEntry) {
        self.entries.push(entry);

        let overflow = self
            .entries
            .len()
            .saturating_sub(GATE_TELEMETRY_MAX_ENTRIES);
        if overflow > 0 {
            self.entries.drain(0..overflow);
        }
    }
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize, specta::Type)]
pub struct GateEvaluationTelemetryEntry {
    pub sequence: u64,
    pub segment_id: String,
    pub candidate_words: u64,
    pub last_emitted_words: u64,
    pub decision: SegmentEmissionDecisionKind,
    pub suppression_reason: Option<SegmentSuppressionReason>,
    pub is_drastic: Option<bool>,
    pub distance: Option<u64>,
    pub normalize_ms: f64,
    pub validation_ms: f64,
    pub drastic_check_ms: f64,
    pub distance_ms: f64,
    pub evaluate_ms: f64,
}

#[derive(Debug, Clone)]
struct EmissionSnapshot {
    normalized_text: String,
    terminal_punctuation: Option<char>,
}

#[derive(Debug, Clone)]
struct PendingCandidate {
    segment_id: String,
    normalized_text: String,
}

impl Default for SegmentEmissionGate {
    fn default() -> Self {
        Self::new()
    }
}

impl SegmentEmissionGate {
    pub fn new() -> Self {
        Self {
            last_emitted: None,
            pending: None,
            next_sequence: 1,
        }
    }

    pub fn evaluate(&mut self, candidate: TranscriptSegment) -> SegmentEmissionGateEvaluation {
        let evaluate_started = Instant::now();
        let segment_id = candidate.id.clone();
        let sequence = self.next_sequence;
        self.next_sequence += 1;

        let normalize_started = Instant::now();
        let raw_text = raw_segment_text(&candidate);
        let normalized_text = normalize_transcript(&raw_text);
        let candidate_terminal = extract_terminal_punctuation(&raw_text);
        let normalize_duration = normalize_started.elapsed();

        let mut telemetry = GateEvaluationTelemetry::new(
            sequence,
            segment_id,
            normalize_duration,
            evaluate_started,
        );
        let validation_started = Instant::now();
        let candidate_words = words(&normalized_text);
        telemetry.candidate_words = candidate_words.len();

        if normalized_text.is_empty() {
            telemetry.validation_duration += validation_started.elapsed();
            self.pending = None;
            return telemetry.suppress(SegmentSuppressionReason::Empty);
        }

        let Some((last_normalized_text, last_terminal)) =
            self.last_emitted.as_ref().map(|snapshot| {
                (
                    snapshot.normalized_text.clone(),
                    snapshot.terminal_punctuation,
                )
            })
        else {
            telemetry.validation_duration += validation_started.elapsed();
            return self.emit(candidate, normalized_text, candidate_terminal, telemetry);
        };

        let last_words = words(&last_normalized_text);
        telemetry.last_emitted_words = last_words.len();

        if normalized_text == last_normalized_text {
            telemetry.validation_duration += validation_started.elapsed();
            if candidate_terminal.is_some() && candidate_terminal != last_terminal {
                return self.emit(candidate, normalized_text, candidate_terminal, telemetry);
            }
            self.pending = None;
            return telemetry.suppress(SegmentSuppressionReason::DuplicateNormalizedText);
        }

        if last_normalized_text.is_empty()
            || normalized_text.starts_with(&last_normalized_text)
            || is_prefix_growth(&last_words, &candidate_words)
        {
            telemetry.validation_duration += validation_started.elapsed();
            return self.emit(candidate, normalized_text, candidate_terminal, telemetry);
        }
        telemetry.validation_duration += validation_started.elapsed();

        let drastic_change = check_drastic_change(&last_words, &candidate_words);
        telemetry.is_drastic = Some(drastic_change.is_drastic);
        telemetry.distance = drastic_change.distance;
        telemetry.drastic_check_duration = drastic_change.duration;
        telemetry.distance_duration = drastic_change.distance_duration;

        if drastic_change.is_drastic {
            if self.pending_confirms(
                candidate.id.as_str(),
                normalized_text.as_str(),
                &candidate_words,
            ) {
                return self.emit(candidate, normalized_text, candidate_terminal, telemetry);
            }

            self.pending = Some(PendingCandidate {
                segment_id: candidate.id,
                normalized_text,
            });
            return telemetry.suppress(SegmentSuppressionReason::PendingDrasticChange);
        }

        self.emit(candidate, normalized_text, candidate_terminal, telemetry)
    }

    pub fn reset_with_emitted(&mut self, segment: &TranscriptSegment) {
        let raw_text = raw_segment_text(segment);
        self.last_emitted = Some(EmissionSnapshot {
            normalized_text: normalize_transcript(&raw_text),
            terminal_punctuation: extract_terminal_punctuation(&raw_text),
        });
        self.pending = None;
    }

    fn emit(
        &mut self,
        candidate: TranscriptSegment,
        normalized_text: String,
        terminal_punctuation: Option<char>,
        telemetry: GateEvaluationTelemetry,
    ) -> SegmentEmissionGateEvaluation {
        self.last_emitted = Some(EmissionSnapshot {
            normalized_text,
            terminal_punctuation,
        });
        self.pending = None;
        telemetry.emit(candidate)
    }

    fn pending_confirms(
        &self,
        segment_id: &str,
        normalized_text: &str,
        candidate_words: &[&str],
    ) -> bool {
        self.pending
            .as_ref()
            .map(|pending| {
                if pending.segment_id != segment_id {
                    return false;
                }

                if pending.normalized_text == normalized_text
                    || normalized_text.starts_with(&pending.normalized_text)
                {
                    return true;
                }

                let pending_words = words(&pending.normalized_text);
                is_prefix_growth(&pending_words, candidate_words)
            })
            .unwrap_or(false)
    }
}

struct GateEvaluationTelemetry {
    sequence: u64,
    segment_id: String,
    candidate_words: usize,
    last_emitted_words: usize,
    is_drastic: Option<bool>,
    distance: Option<usize>,
    normalize_duration: Duration,
    validation_duration: Duration,
    drastic_check_duration: Duration,
    distance_duration: Duration,
    evaluate_started: Instant,
}

struct DrasticChangeCheck {
    is_drastic: bool,
    distance: Option<usize>,
    duration: Duration,
    distance_duration: Duration,
}

impl GateEvaluationTelemetry {
    fn new(
        sequence: u64,
        segment_id: String,
        normalize_duration: Duration,
        evaluate_started: Instant,
    ) -> Self {
        Self {
            sequence,
            segment_id,
            candidate_words: 0,
            last_emitted_words: 0,
            is_drastic: None,
            distance: None,
            normalize_duration,
            validation_duration: Duration::ZERO,
            drastic_check_duration: Duration::ZERO,
            distance_duration: Duration::ZERO,
            evaluate_started,
        }
    }

    fn emit(self, segment: TranscriptSegment) -> SegmentEmissionGateEvaluation {
        let telemetry = self.into_entry(SegmentEmissionDecisionKind::Emit, None);
        log_gate_telemetry(&telemetry);

        SegmentEmissionGateEvaluation {
            decision: SegmentEmissionDecision::Emit(segment),
            telemetry,
        }
    }

    fn suppress(self, reason: SegmentSuppressionReason) -> SegmentEmissionGateEvaluation {
        let telemetry = self.into_entry(SegmentEmissionDecisionKind::Suppress, Some(reason));
        log_gate_telemetry(&telemetry);

        SegmentEmissionGateEvaluation {
            decision: SegmentEmissionDecision::Suppress(reason),
            telemetry,
        }
    }

    fn into_entry(
        self,
        decision: SegmentEmissionDecisionKind,
        suppression_reason: Option<SegmentSuppressionReason>,
    ) -> GateEvaluationTelemetryEntry {
        GateEvaluationTelemetryEntry {
            sequence: self.sequence,
            segment_id: self.segment_id,
            candidate_words: self.candidate_words as u64,
            last_emitted_words: self.last_emitted_words as u64,
            decision,
            suppression_reason,
            is_drastic: self.is_drastic,
            distance: self.distance.map(|distance| distance as u64),
            normalize_ms: elapsed_ms(self.normalize_duration),
            validation_ms: elapsed_ms(self.validation_duration),
            drastic_check_ms: elapsed_ms(self.drastic_check_duration),
            distance_ms: elapsed_ms(self.distance_duration),
            evaluate_ms: elapsed_ms(self.evaluate_started.elapsed()),
        }
    }
}

fn log_gate_telemetry(entry: &GateEvaluationTelemetryEntry) {
    debug!(
        segment_id = %entry.segment_id,
        candidate_words = entry.candidate_words,
        last_emitted_words = entry.last_emitted_words,
        decision = ?entry.decision,
        suppression_reason = ?entry.suppression_reason,
        is_drastic = ?entry.is_drastic,
        distance = ?entry.distance,
        normalize_ms = entry.normalize_ms,
        validation_ms = entry.validation_ms,
        drastic_check_ms = entry.drastic_check_ms,
        distance_ms = entry.distance_ms,
        evaluate_ms = entry.evaluate_ms,
        "segment emission gate evaluated"
    );
}

fn raw_segment_text(segment: &TranscriptSegment) -> String {
    segment
        .items
        .iter()
        .map(|item| item.text.as_str())
        .collect::<Vec<_>>()
        .join("")
}

fn is_prefix_growth(previous_words: &[&str], candidate_words: &[&str]) -> bool {
    candidate_words.len() > previous_words.len()
        && candidate_words
            .iter()
            .zip(previous_words.iter())
            .all(|(candidate, previous)| candidate == previous)
}

fn check_drastic_change(previous_words: &[&str], candidate_words: &[&str]) -> DrasticChangeCheck {
    let started = Instant::now();

    if previous_words.len() < DRASTIC_MIN_OLD_WORDS {
        return DrasticChangeCheck {
            is_drastic: false,
            distance: None,
            duration: started.elapsed(),
            distance_duration: Duration::ZERO,
        };
    }

    let shrink_threshold = previous_words.len() as f32 * DRASTIC_SHRINK_RATIO;
    let is_major_shrink = (candidate_words.len() as f32) <= shrink_threshold;

    let distance_started = Instant::now();
    let distance = levenshtein_distance(previous_words, candidate_words);
    let distance_duration = distance_started.elapsed();

    let ratio_denominator = previous_words.len().max(candidate_words.len()).max(1);
    let is_major_edit = distance >= DRASTIC_MIN_EDIT_WORDS
        && (distance as f32 / ratio_denominator as f32) >= DRASTIC_EDIT_RATIO;

    DrasticChangeCheck {
        is_drastic: is_major_shrink || is_major_edit,
        distance: Some(distance),
        duration: started.elapsed(),
        distance_duration,
    }
}

fn words(text: &str) -> Vec<&str> {
    text.split_whitespace().collect()
}

fn levenshtein_distance(expected: &[&str], actual: &[&str]) -> usize {
    let mut previous: Vec<usize> = (0..=actual.len()).collect();
    let mut current = vec![0; actual.len() + 1];

    for (i, expected_word) in expected.iter().enumerate() {
        current[0] = i + 1;

        for (j, actual_word) in actual.iter().enumerate() {
            let substitution = if expected_word == actual_word { 0 } else { 1 };
            current[j + 1] = (previous[j + 1] + 1)
                .min(current[j] + 1)
                .min(previous[j] + substitution);
        }

        std::mem::swap(&mut previous, &mut current);
    }

    previous[actual.len()]
}

fn elapsed_ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(index: u64, text: &str) -> TranscriptItem {
        TranscriptItem {
            index,
            start_time: 0,
            end_time: 100,
            text: text.to_owned(),
            detected_language: Some("en".to_owned()),
        }
    }

    fn segment(id: &str, text_content: &str) -> TranscriptSegment {
        TranscriptSegment {
            id: id.to_owned(),
            index: 0,
            items: vec![text(0, text_content)],
            is_final: false,
            translation: None,
        }
    }

    fn assert_emits(evaluation: SegmentEmissionGateEvaluation, expected_text: &str) {
        assert_eq!(
            evaluation.telemetry.decision,
            SegmentEmissionDecisionKind::Emit
        );
        assert!(evaluation.telemetry.suppression_reason.is_none());

        match evaluation.decision {
            SegmentEmissionDecision::Emit(segment) => {
                assert_eq!(segment.items[0].text, expected_text);
            }
            SegmentEmissionDecision::Suppress(reason) => {
                panic!("expected emit, suppressed with {reason:?}");
            }
        }
    }

    fn assert_suppresses(
        evaluation: SegmentEmissionGateEvaluation,
        expected_reason: SegmentSuppressionReason,
    ) {
        assert_eq!(
            evaluation.telemetry.decision,
            SegmentEmissionDecisionKind::Suppress
        );
        assert_eq!(
            evaluation.telemetry.suppression_reason,
            Some(expected_reason)
        );

        match evaluation.decision {
            SegmentEmissionDecision::Emit(segment) => {
                panic!("expected suppress, emitted {:?}", segment.items);
            }
            SegmentEmissionDecision::Suppress(reason) => assert_eq!(reason, expected_reason),
        }
    }

    #[test]
    fn replaces_items_without_changing_segment_identity() {
        let mut segments = SegmentAccumulator::new("segment-0");

        let first = segments.replace_items(vec![text(0, "hello")]);
        let second = segments.replace_items(vec![text(0, "hello world")]);

        assert_eq!(first.id, "segment-0");
        assert_eq!(second.id, "segment-0");
        assert_eq!(second.index, 0);
        assert_eq!(second.items[0].text, "hello world");
    }

    #[test]
    fn supports_immediate_rollover() {
        let mut segments = SegmentAccumulator::new("segment-0");
        let next = segments.rollover_now("segment-1");
        assert_eq!(next.id, "segment-1");
        assert_eq!(next.index, 1);
        assert!(next.items.is_empty());
        assert_eq!(segments.current().id, "segment-1");
    }

    #[test]
    fn emission_gate_emits_first_meaningful_update() {
        let mut gate = SegmentEmissionGate::new();

        let evaluation = gate.evaluate(segment("segment-0", "hello"));

        assert_eq!(evaluation.telemetry.sequence, 1);
        assert_eq!(evaluation.telemetry.segment_id, "segment-0");
        assert_eq!(evaluation.telemetry.candidate_words, 1);
        assert_eq!(evaluation.telemetry.last_emitted_words, 0);
        assert!(evaluation.telemetry.evaluate_ms >= evaluation.telemetry.normalize_ms);
        assert_emits(evaluation, "hello");
    }

    #[test]
    fn emission_gate_suppresses_case_and_comma_duplicates_but_emits_terminal_punctuation() {
        let mut gate = SegmentEmissionGate::new();

        assert_emits(
            gate.evaluate(segment("segment-0", "Hello world")),
            "Hello world",
        );

        assert_suppresses(
            gate.evaluate(segment("segment-0", "hello, world")),
            SegmentSuppressionReason::DuplicateNormalizedText,
        );

        assert_emits(
            gate.evaluate(segment("segment-0", "Hello world.")),
            "Hello world.",
        );

        assert_suppresses(
            gate.evaluate(segment("segment-0", "Hello world.")),
            SegmentSuppressionReason::DuplicateNormalizedText,
        );

        assert_suppresses(
            gate.evaluate(segment("segment-0", "Hello world")),
            SegmentSuppressionReason::DuplicateNormalizedText,
        );

        assert_emits(
            gate.evaluate(segment("segment-0", "Hello world?")),
            "Hello world?",
        );
    }

    #[test]
    fn segmenter_splits_completed_sentences_once_next_word_arrives_without_reset() {
        let mut seg = StreamSegmenter::new(SegmentationConfig::default(), 16_000);
        let chunk = 1_600; // 100ms

        let step1 = seg.push_step("Welcome to the stream.", chunk);
        assert_eq!(step1.updates.len(), 1);
        assert_eq!(step1.updates[0].text, "Welcome to the stream.");
        assert_eq!(step1.updates[0].rollover_after, None);
        assert!(!step1.reset_stream);

        let step2 = seg.push_step("Welcome to the stream. Today", chunk);
        assert_eq!(step2.updates.len(), 2);
        assert_eq!(step2.updates[0].text, "Welcome to the stream.");
        assert_eq!(
            step2.updates[0].rollover_after,
            Some(RolloverReason::Sentence)
        );
        assert_eq!(step2.updates[1].text, "Today");
        assert_eq!(step2.updates[1].rollover_after, None);
        assert!(!step2.reset_stream);
    }

    #[test]
    fn segmenter_avoids_splitting_short_interjections_decimals_and_abbreviations() {
        let mut seg = StreamSegmenter::new(SegmentationConfig::default(), 16_000);
        let chunk = 1_600;

        let step1 = seg.push_step("Yeah. Let's get started", chunk);
        assert_eq!(step1.updates.len(), 1);
        assert_eq!(step1.updates[0].text, "Yeah. Let's get started");
        assert_eq!(step1.updates[0].rollover_after, None);

        let step2 = seg.push_step(
            "Yeah. Let's get started with Dr. Smith at $9.50 today",
            chunk,
        );
        assert_eq!(step2.updates.len(), 1);
        assert_eq!(step2.updates[0].rollover_after, None);

        let step3 = seg.push_step(
            "Yeah. Let's get started with Dr. Smith at $9.50 today... right now",
            chunk,
        );
        assert_eq!(step3.updates.len(), 1);
        assert_eq!(step3.updates[0].rollover_after, None);

        let step4 = seg.push_step(
            "Yeah. Let's get started with Dr. Smith at $9.50 today... right now! Next",
            chunk,
        );
        assert_eq!(step4.updates.len(), 2);
        assert_eq!(
            step4.updates[0].text,
            "Yeah. Let's get started with Dr. Smith at $9.50 today... right now!"
        );
        assert_eq!(
            step4.updates[0].rollover_after,
            Some(RolloverReason::Sentence)
        );
        assert_eq!(step4.updates[1].text, "Next");
    }

    #[test]
    fn segmenter_handles_pause_rollover_and_stream_reset_for_unpunctuated_speech() {
        let mut seg = StreamSegmenter::new(
            SegmentationConfig {
                pause_ms: 1_000,
                ..SegmentationConfig::default()
            },
            16_000,
        );

        let step1 = seg.push_step("привет мир это тест", 3_200);
        assert_eq!(step1.updates.len(), 1);
        assert!(!step1.reset_stream);

        // 800ms of unchanged text: not yet a pause
        let step2 = seg.push_step("привет мир это тест", 12_800);
        assert!(step2.updates.is_empty());
        assert_eq!(step2.rollover_without_emit, None);
        assert!(!step2.reset_stream);

        // +200ms reaches 1000ms pause threshold
        let step3 = seg.push_step("привет мир это тест", 3_200);
        assert!(step3.updates.is_empty());
        assert_eq!(step3.rollover_without_emit, Some(RolloverReason::Pause));
        assert!(step3.reset_stream);

        // Next utterance after stream reset starts cleanly at current audio timestamp
        let step4 = seg.push_step("новая фраза", 3_200);
        assert_eq!(step4.updates.len(), 1);
        assert_eq!(step4.updates[0].text, "новая фраза");
        assert_eq!(step4.updates[0].start_ms, 1_400);
    }

    #[test]
    fn segmenter_soft_cap_prefers_clause_boundary_without_resetting_until_hard_ceiling() {
        let mut seg = StreamSegmenter::new(
            SegmentationConfig {
                break_on_sentences: false,
                pause_ms: 1_000,
                max_segment_s: 10,
                max_segment_words: 0,
            },
            16_000,
        );

        // 9s of speech, below 10s cap
        let s1 = seg.push_step("one two three, four five six", 9 * 16_000);
        assert_eq!(s1.updates.len(), 1);
        assert_eq!(s1.updates[0].rollover_after, None);

        // +2s crosses 10s soft cap -> prefers splitting after comma in second half
        let s2 = seg.push_step("one two three, four five six, seven eight", 2 * 16_000);
        assert_eq!(s2.updates.len(), 2);
        assert_eq!(s2.updates[0].text, "one two three, four five six,");
        assert_eq!(s2.updates[0].rollover_after, Some(RolloverReason::SoftCap));
        assert_eq!(s2.updates[1].text, "seven eight");
        assert!(!s2.reset_stream);
    }

    #[test]
    fn segmenter_respects_optional_max_word_cap_and_live_config_updates() {
        let mut seg = StreamSegmenter::new(SegmentationConfig::default(), 16_000);
        let text = "w1 w2 w3 w4 w5 w6 w7 w8 w9 w10 w11";

        let s1 = seg.push_step(text, 1_600);
        assert_eq!(s1.updates.len(), 1);
        assert_eq!(s1.updates[0].rollover_after, None);

        seg.set_config(SegmentationConfig {
            max_segment_words: 10,
            ..SegmentationConfig::default()
        });
        let s2 = seg.push_step("w1 w2 w3 w4 w5 w6 w7 w8 w9 w10 w11 w12", 1_600);
        assert_eq!(s2.updates.len(), 2);
        assert_eq!(s2.updates[0].text, "w1 w2 w3 w4 w5 w6 w7 w8 w9 w10 w11");
        assert_eq!(s2.updates[0].rollover_after, Some(RolloverReason::SoftCap));
        assert_eq!(s2.updates[1].text, "w12");
    }

    #[test]
    fn segmenter_resets_idle_empty_stream_without_rolling_over() {
        let mut seg = StreamSegmenter::new(SegmentationConfig::default(), 16_000);
        let s1 = seg.push_step("", 10 * 16_000);
        assert!(s1.updates.is_empty());
        assert_eq!(s1.rollover_without_emit, None);
        assert!(s1.reset_stream);
    }

    #[test]
    fn segmentation_config_validation_checks_bounds() {
        assert!(SegmentationConfig::default().validate().is_ok());
        assert!(SegmentationConfig {
            pause_ms: 399,
            ..SegmentationConfig::default()
        }
        .validate()
        .is_err());
        assert!(SegmentationConfig {
            max_segment_s: 91,
            ..SegmentationConfig::default()
        }
        .validate()
        .is_err());
        assert!(SegmentationConfig {
            max_segment_words: 5,
            ..SegmentationConfig::default()
        }
        .validate()
        .is_err());
        assert!(SegmentationConfig {
            max_segment_words: 25,
            ..SegmentationConfig::default()
        }
        .validate()
        .is_ok());
    }

    #[test]
    fn emission_gate_suppresses_blank_updates() {
        let mut gate = SegmentEmissionGate::new();

        assert_emits(
            gate.evaluate(segment("segment-0", "hello world")),
            "hello world",
        );

        assert_suppresses(
            gate.evaluate(segment("segment-0", "")),
            SegmentSuppressionReason::Empty,
        );
    }

    #[test]
    fn emission_gate_emits_prefix_and_subword_growth_immediately() {
        let mut gate = SegmentEmissionGate::new();

        assert_emits(
            gate.evaluate(segment("segment-0", "hello yel")),
            "hello yel",
        );
        assert_emits(
            gate.evaluate(segment("segment-0", "hello yellow")),
            "hello yellow",
        );
        assert_emits(
            gate.evaluate(segment("segment-0", "hello yellow again")),
            "hello yellow again",
        );
    }

    #[test]
    fn emission_gate_holds_drastic_rewrite_until_repeat() {
        let mut gate = SegmentEmissionGate::new();

        assert_emits(
            gate.evaluate(segment("segment-0", "alpha beta gamma delta")),
            "alpha beta gamma delta",
        );

        assert_suppresses(
            gate.evaluate(segment("segment-0", "one two three four")),
            SegmentSuppressionReason::PendingDrasticChange,
        );
        assert_emits(
            gate.evaluate(segment("segment-0", "one two three four")),
            "one two three four",
        );
    }

    #[test]
    fn emission_gate_emits_drastic_rewrite_when_next_update_extends_pending_text() {
        let mut gate = SegmentEmissionGate::new();

        assert_emits(
            gate.evaluate(segment("segment-0", "alpha beta gamma delta")),
            "alpha beta gamma delta",
        );

        assert_suppresses(
            gate.evaluate(segment("segment-0", "one two three four")),
            SegmentSuppressionReason::PendingDrasticChange,
        );
        assert_emits(
            gate.evaluate(segment("segment-0", "one two three four five")),
            "one two three four five",
        );
    }

    #[test]
    fn emission_gate_reset_allows_next_segment_text() {
        let mut gate = SegmentEmissionGate::new();
        assert_emits(
            gate.evaluate(segment("segment-0", "alpha beta gamma delta")),
            "alpha beta gamma delta",
        );

        let empty_next = TranscriptSegment {
            id: "segment-1".to_owned(),
            index: 1,
            items: Vec::new(),
            is_final: false,
            translation: None,
        };
        gate.reset_with_emitted(&empty_next);

        assert_emits(
            gate.evaluate(segment("segment-1", "brand new sentence")),
            "brand new sentence",
        );
    }

    #[test]
    fn gate_telemetry_state_keeps_latest_entries() {
        let mut state = GateTelemetryState::default();
        let mut gate = SegmentEmissionGate::new();

        for index in 0..70 {
            let evaluation = gate.evaluate(segment("segment-0", &format!("word-{index}")));
            state.push(evaluation.telemetry);
        }

        assert_eq!(state.entries.len(), GATE_TELEMETRY_MAX_ENTRIES);
        assert_eq!(state.entries.first().unwrap().sequence, 21);
        assert_eq!(state.entries.last().unwrap().sequence, 70);
    }
}
