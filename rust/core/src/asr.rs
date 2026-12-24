use std::fs;
use std::path::{Path, PathBuf};

use anyhow::{anyhow, Context};
use serde::{Deserialize, Serialize};

#[cfg(feature = "asr-runtime")]
use std::{
    sync::atomic::Ordering,
    time::{Duration, Instant},
};

#[cfg(feature = "asr-runtime")]
use tracing::debug;

#[cfg(feature = "asr-runtime")]
use crate::audio::Cancellation;

pub const DEFAULT_SAMPLE_RATE: u32 = 16_000;
pub const DEFAULT_FEATURE_DIM: i32 = 80;
pub const DEFAULT_CHUNK_MS: u32 = 160;
pub const DEFAULT_PRIME_SILENCE_MS: u32 = 160;
pub const DEFAULT_NUM_THREADS: i32 = 4;

#[derive(Debug, Default, Serialize, Deserialize, Clone, PartialEq, Eq, specta::Type)]
#[serde(default)]
pub struct TranscriptItem {
    pub index: u64,
    pub start_time: i64,
    pub end_time: i64,
    pub text: String,
    pub detected_language: Option<String>,
}

#[derive(Debug, Default, Serialize, Deserialize, Clone, PartialEq, Eq, specta::Type)]
#[serde(default)]
pub struct SegmentTranslation {
    pub text: String,
    pub source_language: String,
    pub target_language: String,
    pub model_id: String,
}

#[derive(Debug, Default, Serialize, Deserialize, Clone, PartialEq, Eq, specta::Type)]
#[serde(default)]
pub struct TranscriptSegment {
    pub id: String,
    pub index: u64,
    pub items: Vec<TranscriptItem>,
    pub is_final: bool,
    pub translation: Option<SegmentTranslation>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, specta::Type)]
#[serde(default)]
pub struct EndpointRules {
    pub enabled: bool,
    pub rule1_min_trailing_silence: f32,
    pub rule2_min_trailing_silence: f32,
    pub rule3_min_utterance_length: f32,
}

impl Default for EndpointRules {
    fn default() -> Self {
        Self {
            enabled: true,
            rule1_min_trailing_silence: 2.4,
            rule2_min_trailing_silence: 1.2,
            rule3_min_utterance_length: 20.0,
        }
    }
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, specta::Type)]
#[serde(default)]
pub struct StreamingConfig {
    pub chunk_ms: u32,
    pub num_threads: i32,
    pub provider: String,
    pub prime_silence_ms: u32,
    pub endpoint: EndpointRules,
}

impl Default for StreamingConfig {
    fn default() -> Self {
        Self {
            chunk_ms: DEFAULT_CHUNK_MS,
            num_threads: DEFAULT_NUM_THREADS,
            provider: "cpu".to_owned(),
            prime_silence_ms: DEFAULT_PRIME_SILENCE_MS,
            endpoint: EndpointRules::default(),
        }
    }
}

impl StreamingConfig {
    pub fn effective_threads(&self) -> i32 {
        let available = std::thread::available_parallelism()
            .map(|count| count.get() as i32)
            .unwrap_or(DEFAULT_NUM_THREADS);
        self.num_threads.max(1).min(available.max(1))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModelArchitecture {
    Transducer {
        encoder: PathBuf,
        decoder: PathBuf,
        joiner: PathBuf,
    },
    ToneCtc {
        model: PathBuf,
    },
    NemoCtc {
        model: PathBuf,
    },
    Zipformer2Ctc {
        model: PathBuf,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelPackSpec {
    pub root: PathBuf,
    pub name: String,
    pub tokens: PathBuf,
    pub architecture: ModelArchitecture,
    pub sample_rate: u32,
    pub feature_dim: i32,
    pub language: Option<String>,
    pub model_type: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
#[serde(default)]
struct PackManifestFile {
    name: Option<String>,
    architecture: Option<String>,
    language: Option<String>,
    sample_rate: Option<u32>,
    feature_dim: Option<i32>,
    model_type: Option<String>,
    tokens: Option<String>,
    encoder: Option<String>,
    decoder: Option<String>,
    joiner: Option<String>,
    model: Option<String>,
}

impl ModelPackSpec {
    pub fn detect(dir: impl AsRef<Path>) -> Result<Self, anyhow::Error> {
        let root = dir.as_ref();
        if root.is_file() {
            return Err(anyhow!(
                "Expected a sherpa-onnx model pack directory, but got a file: {}. Choose a folder containing tokens.txt and ONNX model files.",
                root.display()
            ));
        }
        if !root.is_dir() {
            return Err(anyhow!(
                "Model pack directory does not exist: {}",
                root.display()
            ));
        }

        let manifest = read_optional_manifest(root)?;
        let dir_name = root
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("model-pack")
            .to_owned();
        let name = manifest.name.clone().unwrap_or_else(|| dir_name.clone());

        let tokens = match manifest.tokens.as_deref() {
            Some(rel) => root.join(rel),
            None => root.join("tokens.txt"),
        };
        if !tokens.is_file() {
            return Err(anyhow!(
                "Model pack directory {} is missing tokens.txt",
                root.display()
            ));
        }

        let onnx_files = list_onnx_files(root)?;
        let architecture = detect_architecture(root, &dir_name, &onnx_files, &manifest)?;
        let sample_rate = manifest.sample_rate.unwrap_or_else(|| match architecture {
            ModelArchitecture::ToneCtc { .. } => 8_000,
            _ => DEFAULT_SAMPLE_RATE,
        });
        let feature_dim = manifest.feature_dim.unwrap_or(DEFAULT_FEATURE_DIM);
        let language = manifest.language.or_else(|| infer_language_hint(&dir_name));

        Ok(Self {
            root: root.to_path_buf(),
            name,
            tokens,
            architecture,
            sample_rate,
            feature_dim,
            language,
            model_type: manifest.model_type,
        })
    }
}

fn read_optional_manifest(root: &Path) -> Result<PackManifestFile, anyhow::Error> {
    let manifest_path = root.join("pack.json");
    if !manifest_path.is_file() {
        return Ok(PackManifestFile::default());
    }
    let raw = fs::read_to_string(&manifest_path)
        .with_context(|| format!("failed to read {}", manifest_path.display()))?;
    serde_json::from_str(&raw)
        .with_context(|| format!("failed to parse {}", manifest_path.display()))
}

fn list_onnx_files(root: &Path) -> Result<Vec<PathBuf>, anyhow::Error> {
    let mut files = Vec::new();
    for entry in fs::read_dir(root)
        .with_context(|| format!("failed to read directory {}", root.display()))?
    {
        let entry = entry?;
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .and_then(|ext| ext.to_str())
                .is_some_and(|ext| ext.eq_ignore_ascii_case("onnx"))
        {
            files.push(path);
        }
    }
    files.sort();
    Ok(files)
}

fn select_onnx_by_prefix(files: &[PathBuf], prefix: &str) -> Option<PathBuf> {
    let mut matches: Vec<&PathBuf> = files
        .iter()
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.to_ascii_lowercase().starts_with(prefix))
        })
        .collect();
    if matches.is_empty() {
        return None;
    }
    // Prefer quantized INT8 bundles when both FP32 and INT8 variants sit side-by-side.
    matches.sort_by_key(|path| {
        let lower = path
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let int8_rank = if lower.contains(".int8.") { 0 } else { 1 };
        (int8_rank, lower)
    });
    Some(matches[0].clone())
}

fn detect_architecture(
    root: &Path,
    dir_name: &str,
    onnx_files: &[PathBuf],
    manifest: &PackManifestFile,
) -> Result<ModelArchitecture, anyhow::Error> {
    let encoder = manifest
        .encoder
        .as_deref()
        .map(|rel| root.join(rel))
        .or_else(|| select_onnx_by_prefix(onnx_files, "encoder"));
    let decoder = manifest
        .decoder
        .as_deref()
        .map(|rel| root.join(rel))
        .or_else(|| select_onnx_by_prefix(onnx_files, "decoder"));
    let joiner = manifest
        .joiner
        .as_deref()
        .map(|rel| root.join(rel))
        .or_else(|| select_onnx_by_prefix(onnx_files, "joiner"));

    if let (Some(encoder), Some(decoder), Some(joiner)) = (encoder, decoder, joiner) {
        if !encoder.is_file() || !decoder.is_file() || !joiner.is_file() {
            return Err(anyhow!(
                "Transducer pack {} is missing one of encoder/decoder/joiner ONNX files",
                root.display()
            ));
        }
        return Ok(ModelArchitecture::Transducer {
            encoder,
            decoder,
            joiner,
        });
    }

    let ctc_model = manifest
        .model
        .as_deref()
        .map(|rel| root.join(rel))
        .or_else(|| select_onnx_by_prefix(onnx_files, "model"));

    if let Some(model) = ctc_model {
        if !model.is_file() {
            return Err(anyhow!("CTC model file {} does not exist", model.display()));
        }
        let hint = manifest
            .architecture
            .as_deref()
            .unwrap_or(dir_name)
            .to_ascii_lowercase();
        if hint.contains("t-one") || hint.contains("t_one") || hint.contains("tone") {
            return Ok(ModelArchitecture::ToneCtc { model });
        }
        if hint.contains("nemo") {
            return Ok(ModelArchitecture::NemoCtc { model });
        }
        return Ok(ModelArchitecture::Zipformer2Ctc { model });
    }

    Err(anyhow!(
        "Model pack directory {} does not contain a recognized streaming ONNX layout (expected encoder/decoder/joiner*.onnx or model*.onnx)",
        root.display()
    ))
}

fn infer_language_hint(dir_name: &str) -> Option<String> {
    let lower = dir_name.to_ascii_lowercase();
    let tokens: Vec<&str> = lower
        .split(|ch: char| !ch.is_ascii_alphanumeric())
        .filter(|token| !token.is_empty())
        .collect();
    if tokens.contains(&"ru") || tokens.contains(&"russian") {
        return Some("ru".to_owned());
    }
    if tokens.contains(&"en") || tokens.contains(&"english") || tokens.contains(&"nemotron") {
        return Some("en".to_owned());
    }
    None
}

/// Clean minor SentencePiece/BPE detokenizer spacing quirks observed on Nemotron-0.6B
/// (for example `historic$9.5 billion` -> `historic $9.5 billion`, `At$280,000` -> `At $280,000`).
pub fn clean_detokenized_text(raw: &str) -> String {
    let mut fixed = String::with_capacity(raw.len() + 8);
    let mut prev: Option<char> = None;

    for ch in raw.chars() {
        if ch == '$' && prev.is_some_and(char::is_alphanumeric) {
            fixed.push(' ');
        }
        fixed.push(ch);
        prev = Some(ch);
    }

    fixed.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Default, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct StreamingStepOutput {
    pub raw_text: String,
    pub text: String,
    pub is_endpoint: bool,
    pub decode_steps: u32,
    pub inference_ms: f64,
    pub detected_language: Option<String>,
}

#[cfg(feature = "asr-runtime")]
fn is_cancelled(cancelled: Option<&Cancellation>) -> bool {
    cancelled.is_some_and(|flag| flag.load(Ordering::Acquire))
}

#[cfg(feature = "asr-runtime")]
pub struct SherpaStreamingEngine {
    pack: ModelPackSpec,
    config: StreamingConfig,
    recognizer: sherpa_onnx::OnlineRecognizer,
    stream: sherpa_onnx::OnlineStream,
    stream_input_sample_rate: Option<u32>,
    primed: bool,
}

#[cfg(feature = "asr-runtime")]
impl SherpaStreamingEngine {
    pub fn from_dir(dir: impl AsRef<Path>, config: StreamingConfig) -> Result<Self, anyhow::Error> {
        let pack = ModelPackSpec::detect(dir)?;
        Self::new(pack, config)
    }

    pub fn new(pack: ModelPackSpec, config: StreamingConfig) -> Result<Self, anyhow::Error> {
        let recognizer_config = build_recognizer_config(&pack, &config);
        debug!(
            pack = %pack.name,
            provider = %config.provider,
            threads = config.effective_threads(),
            sample_rate = pack.sample_rate,
            "creating sherpa-onnx OnlineRecognizer"
        );
        let recognizer =
            sherpa_onnx::OnlineRecognizer::create(&recognizer_config).ok_or_else(|| {
                anyhow!(
                    "sherpa-onnx failed to create OnlineRecognizer for pack {} (provider={})",
                    pack.root.display(),
                    config.provider
                )
            })?;
        let stream = recognizer.create_stream();
        Ok(Self {
            pack,
            config,
            recognizer,
            stream,
            stream_input_sample_rate: None,
            primed: false,
        })
    }

    pub fn pack(&self) -> &ModelPackSpec {
        &self.pack
    }

    pub fn config(&self) -> &StreamingConfig {
        &self.config
    }

    pub fn sample_rate(&self) -> u32 {
        self.pack.sample_rate
    }

    pub fn reset_stream(&mut self) {
        self.recognizer.reset(&self.stream);
        self.stream_input_sample_rate = None;
        self.primed = false;
    }

    pub fn accept_samples(
        &mut self,
        samples: &[f32],
        input_sample_rate: u32,
        cancelled: Option<&Cancellation>,
    ) -> Result<Option<StreamingStepOutput>, anyhow::Error> {
        if is_cancelled(cancelled) {
            return Ok(None);
        }
        let stream_rate = *self
            .stream_input_sample_rate
            .get_or_insert(input_sample_rate);
        self.prime_if_needed(stream_rate);
        let started = Instant::now();
        if !samples.is_empty() {
            self.stream.accept_waveform(stream_rate as i32, samples);
        }

        let Some(decode_steps) = self.decode_ready(cancelled) else {
            return Ok(None);
        };

        let raw_text = self
            .recognizer
            .get_result(&self.stream)
            .map(|result| result.text)
            .unwrap_or_default();
        let text = clean_detokenized_text(&raw_text);
        let is_endpoint = self.recognizer.is_endpoint(&self.stream);

        Ok(Some(StreamingStepOutput {
            raw_text,
            text,
            is_endpoint,
            decode_steps,
            inference_ms: elapsed_ms(started.elapsed()),
            detected_language: self.pack.language.clone(),
        }))
    }

    pub fn finish_and_flush(
        &mut self,
        cancelled: Option<&Cancellation>,
    ) -> Result<Option<StreamingStepOutput>, anyhow::Error> {
        if is_cancelled(cancelled) {
            return Ok(None);
        }
        let started = Instant::now();
        // Tail padding gives streaming encoders enough lookahead frames to flush final words.
        let flush_rate = self
            .stream_input_sample_rate
            .unwrap_or(self.pack.sample_rate);
        let tail_samples = (flush_rate as usize * 320) / 1000;
        if tail_samples > 0 {
            let tail = vec![0.0_f32; tail_samples];
            self.stream.accept_waveform(flush_rate as i32, &tail);
        }
        self.stream.input_finished();

        let Some(decode_steps) = self.decode_ready(cancelled) else {
            return Ok(None);
        };

        let raw_text = self
            .recognizer
            .get_result(&self.stream)
            .map(|result| result.text)
            .unwrap_or_default();
        let text = clean_detokenized_text(&raw_text);
        let is_endpoint = self.recognizer.is_endpoint(&self.stream);

        Ok(Some(StreamingStepOutput {
            raw_text,
            text,
            is_endpoint,
            decode_steps,
            inference_ms: elapsed_ms(started.elapsed()),
            detected_language: self.pack.language.clone(),
        }))
    }

    fn prime_if_needed(&mut self, stream_rate: u32) {
        if self.primed {
            return;
        }
        self.primed = true;
        if self.config.prime_silence_ms == 0 {
            return;
        }
        let silence_samples = (stream_rate as usize * self.config.prime_silence_ms as usize) / 1000;
        if silence_samples > 0 {
            let silence = vec![0.0_f32; silence_samples];
            self.stream.accept_waveform(stream_rate as i32, &silence);
        }
    }

    fn decode_ready(&self, cancelled: Option<&Cancellation>) -> Option<u32> {
        let mut steps = 0_u32;
        while self.recognizer.is_ready(&self.stream) {
            if is_cancelled(cancelled) {
                return None;
            }
            self.recognizer.decode(&self.stream);
            steps += 1;
        }
        Some(steps)
    }
}

#[cfg(feature = "asr-runtime")]
fn build_recognizer_config(
    pack: &ModelPackSpec,
    config: &StreamingConfig,
) -> sherpa_onnx::OnlineRecognizerConfig {
    let mut rec = sherpa_onnx::OnlineRecognizerConfig::default();
    rec.feat_config.sample_rate = pack.sample_rate as i32;
    rec.feat_config.feature_dim = pack.feature_dim;

    rec.model_config.tokens = Some(pack.tokens.to_string_lossy().into_owned());
    rec.model_config.num_threads = config.effective_threads();
    rec.model_config.provider = Some(config.provider.clone());
    rec.model_config.model_type = pack.model_type.clone();

    match &pack.architecture {
        ModelArchitecture::Transducer {
            encoder,
            decoder,
            joiner,
        } => {
            rec.model_config.transducer.encoder = Some(encoder.to_string_lossy().into_owned());
            rec.model_config.transducer.decoder = Some(decoder.to_string_lossy().into_owned());
            rec.model_config.transducer.joiner = Some(joiner.to_string_lossy().into_owned());
        }
        ModelArchitecture::ToneCtc { model } => {
            rec.model_config.t_one_ctc.model = Some(model.to_string_lossy().into_owned());
        }
        ModelArchitecture::NemoCtc { model } => {
            rec.model_config.nemo_ctc.model = Some(model.to_string_lossy().into_owned());
        }
        ModelArchitecture::Zipformer2Ctc { model } => {
            rec.model_config.zipformer2_ctc.model = Some(model.to_string_lossy().into_owned());
        }
    }

    rec.decoding_method = Some("greedy_search".to_owned());
    rec.enable_endpoint = config.endpoint.enabled;
    rec.rule1_min_trailing_silence = config.endpoint.rule1_min_trailing_silence;
    rec.rule2_min_trailing_silence = config.endpoint.rule2_min_trailing_silence;
    rec.rule3_min_utterance_length = config.endpoint.rule3_min_utterance_length;

    rec
}

#[cfg(feature = "asr-runtime")]
fn elapsed_ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn make_temp_dir(label: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!(
            "scrybe-asr-test-{label}-{}-{nanos}",
            std::process::id()
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn touch(path: &Path) {
        fs::write(path, b"placeholder").unwrap();
    }

    #[test]
    fn cleans_missing_space_before_dollar_sign() {
        assert_eq!(
            clean_detokenized_text("historic$9.5 billion deal"),
            "historic $9.5 billion deal"
        );
        assert_eq!(
            clean_detokenized_text("At$280,000 per year"),
            "At $280,000 per year"
        );
        assert_eq!(clean_detokenized_text("  $9.5 billion  "), "$9.5 billion");
        assert_eq!(clean_detokenized_text("($100) total"), "($100) total");
        assert_eq!(
            clean_detokenized_text("already $50 and  extra   spaces"),
            "already $50 and extra spaces"
        );
        assert_eq!(clean_detokenized_text("  Привет,   мир! "), "Привет, мир!");
        assert_eq!(clean_detokenized_text("   "), "");
    }

    #[test]
    fn detects_transducer_pack_and_prefers_int8() {
        let dir = make_temp_dir("nemotron-en-0.6b-160");
        touch(&dir.join("tokens.txt"));
        touch(&dir.join("encoder.onnx"));
        touch(&dir.join("encoder.int8.onnx"));
        touch(&dir.join("decoder.int8.onnx"));
        touch(&dir.join("joiner.onnx"));
        touch(&dir.join("joiner.int8.onnx"));

        let spec = ModelPackSpec::detect(&dir).unwrap();
        assert_eq!(spec.sample_rate, 16_000);
        assert_eq!(spec.feature_dim, 80);
        assert_eq!(spec.language.as_deref(), Some("en"));
        match spec.architecture {
            ModelArchitecture::Transducer {
                encoder,
                decoder,
                joiner,
            } => {
                assert_eq!(encoder.file_name().unwrap(), "encoder.int8.onnx");
                assert_eq!(decoder.file_name().unwrap(), "decoder.int8.onnx");
                assert_eq!(joiner.file_name().unwrap(), "joiner.int8.onnx");
            }
            other => panic!("expected transducer, got {other:?}"),
        }

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn detects_russian_zipformer_transducer_and_tone_ctc() {
        let ru_zip = make_temp_dir("sherpa-onnx-streaming-zipformer-small-ru-vosk-2025-08-16");
        touch(&ru_zip.join("tokens.txt"));
        touch(&ru_zip.join("encoder-epoch-99-avg-1.int8.onnx"));
        touch(&ru_zip.join("decoder-epoch-99-avg-1.onnx"));
        touch(&ru_zip.join("joiner-epoch-99-avg-1.int8.onnx"));

        let spec = ModelPackSpec::detect(&ru_zip).unwrap();
        assert_eq!(spec.language.as_deref(), Some("ru"));
        assert_eq!(spec.sample_rate, 16_000);
        assert!(matches!(
            spec.architecture,
            ModelArchitecture::Transducer { .. }
        ));
        let _ = fs::remove_dir_all(&ru_zip);

        let ru_tone = make_temp_dir("sherpa-onnx-streaming-t-one-russian-2025-09-08");
        touch(&ru_tone.join("tokens.txt"));
        touch(&ru_tone.join("model.onnx"));

        let spec = ModelPackSpec::detect(&ru_tone).unwrap();
        assert_eq!(spec.language.as_deref(), Some("ru"));
        assert_eq!(spec.sample_rate, 8_000);
        assert!(matches!(
            spec.architecture,
            ModelArchitecture::ToneCtc { .. }
        ));
        let _ = fs::remove_dir_all(&ru_tone);
    }

    #[test]
    fn rejects_legacy_bin_file_and_missing_tokens() {
        let dir = make_temp_dir("invalid");
        let bin = dir.join("ggml-base-q8_0.bin");
        touch(&bin);

        let err = ModelPackSpec::detect(&bin).unwrap_err();
        assert!(err.to_string().contains("model pack directory"));

        let err = ModelPackSpec::detect(&dir).unwrap_err();
        assert!(err.to_string().contains("tokens.txt"));

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn respects_pack_json_manifest_overrides() {
        let dir = make_temp_dir("custom-pack");
        touch(&dir.join("vocab.txt"));
        touch(&dir.join("enc.onnx"));
        touch(&dir.join("dec.onnx"));
        touch(&dir.join("joi.onnx"));
        fs::write(
            dir.join("pack.json"),
            r#"{
                "name": "Custom Nemotron",
                "language": "en",
                "sample_rate": 16000,
                "feature_dim": 80,
                "tokens": "vocab.txt",
                "encoder": "enc.onnx",
                "decoder": "dec.onnx",
                "joiner": "joi.onnx"
            }"#,
        )
        .unwrap();

        let spec = ModelPackSpec::detect(&dir).unwrap();
        assert_eq!(spec.name, "Custom Nemotron");
        assert_eq!(spec.language.as_deref(), Some("en"));
        assert_eq!(spec.tokens.file_name().unwrap(), "vocab.txt");

        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn transcript_item_deserializes_legacy_payloads_without_language() {
        let item: TranscriptItem =
            serde_json::from_str(r#"{"index":3,"start_time":10,"end_time":50,"text":"hello"}"#)
                .unwrap();
        assert_eq!(item.index, 3);
        assert_eq!(item.text, "hello");
        assert_eq!(item.detected_language, None);
    }

    #[test]
    fn transcript_segment_wire_format_roundtrips_with_language_metadata() {
        let segment = TranscriptSegment {
            id: "seg-1".to_owned(),
            index: 2,
            items: vec![TranscriptItem {
                index: 0,
                start_time: 0,
                end_time: 120,
                text: "Привет".to_owned(),
                detected_language: Some("ru".to_owned()),
            }],
            is_final: true,
            translation: Some(SegmentTranslation {
                text: "Hello".to_owned(),
                source_language: "rus".to_owned(),
                target_language: "eng".to_owned(),
                model_id: "mozilla-v3.1-rus-eng".to_owned(),
            }),
        };
        let wire = serde_json::to_string(&segment).unwrap();
        let restored: TranscriptSegment = serde_json::from_str(&wire).unwrap();
        assert_eq!(restored, segment);

        let legacy: TranscriptSegment =
            serde_json::from_str(r#"{"id":"seg-0","index":0,"items":[]}"#).unwrap();
        assert!(!legacy.is_final);
        assert_eq!(legacy.translation, None);
    }

    #[test]
    fn streaming_config_defaults_fill_missing_fields() {
        let cfg: StreamingConfig = serde_json::from_str(r#"{"chunk_ms": 80}"#).unwrap();
        assert_eq!(cfg.chunk_ms, 80);
        assert_eq!(cfg.num_threads, DEFAULT_NUM_THREADS);
        assert_eq!(cfg.provider, "cpu");
        assert_eq!(cfg.prime_silence_ms, DEFAULT_PRIME_SILENCE_MS);
        assert!(cfg.endpoint.enabled);
    }

    #[cfg(feature = "asr-runtime")]
    #[test]
    fn cancellation_flag_short_circuits_check() {
        use std::sync::{atomic::AtomicBool, Arc};
        let flag = Arc::new(AtomicBool::new(false));
        assert!(!is_cancelled(Some(&flag)));
        assert!(!is_cancelled(None));
        flag.store(true, Ordering::Release);
        assert!(is_cancelled(Some(&flag)));
    }

    #[cfg(feature = "asr-runtime")]
    #[test]
    #[ignore = "requires SCRYBE_TEST_MODEL pointing to a local sherpa-onnx pack directory; run pnpm test:inference"]
    fn native_inference_stops_after_cancellation() {
        use std::sync::{atomic::AtomicBool, Arc};
        let model = std::env::var("SCRYBE_TEST_MODEL")
            .expect("Set SCRYBE_TEST_MODEL to a local sherpa-onnx model pack directory");
        let mut engine =
            SherpaStreamingEngine::from_dir(&model, StreamingConfig::default()).unwrap();
        let fixture = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/transcription/basic_en_short.wav");
        let audio = crate::validation::load_wav_fixture(fixture).unwrap();
        let cancelled = Arc::new(AtomicBool::new(true));
        let result = engine
            .accept_samples(&audio.samples, DEFAULT_SAMPLE_RATE, Some(&cancelled))
            .unwrap();
        assert!(
            result.is_none(),
            "Cancelled streaming inference returned output"
        );
    }
}
