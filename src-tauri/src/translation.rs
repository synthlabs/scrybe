use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

use scrybe_core::asr::{SegmentTranslation, TranscriptSegment};
use serde::{Deserialize, Serialize};
use synth_translate::{
    plugin::{
        dto::{
            InstallPhaseDto, InstallProgressDto, InstallationDto, InstallationStateDto,
            InventoryDto, ModelDto, PairDto, ServicePhase,
        },
        ErrorCode, ServiceError, TranslationExt, TranslationService,
    },
    DetectionPolicy, Language, LanguagePair, SkipReason, SourceLanguage, TranslationOutcome,
    TranslationRequest,
};
use tauri::{AppHandle, Manager};
use tauri_svelte_synced_store::StateSyncer;
use tokio::sync::{mpsc, Notify};
use tracing::{debug, error, warn};

use crate::{
    session::{RunControl, SessionRuntime},
    settings::{
        publish_translation_model_progress, ModelProgressOrigin, ModelProgressStage,
        SettingsRuntime, TranslationModelProgress, TranslationProgressGuard,
    },
    types::{AppState, ModelSource, TranslationConfig, TranslationLanguage, TranslationTimingMode},
    ws::WebsocketManager,
    InternalState, SharedAsrEngine,
};

const PARTIAL_DEBOUNCE: Duration = Duration::from_millis(150);
const DEFAULT_CHUNK_MAX_WORDS: usize = 50;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum TranslationRuntimeStatus {
    #[default]
    Disabled,
    Downloading,
    Ready,
    ModelMissing,
    SameLanguage,
    Paused,
    Unavailable,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq, Eq, specta::Type)]
#[serde(default)]
pub(crate) struct TranslationRuntimeState {
    pub status: TranslationRuntimeStatus,
    pub source_language: Option<String>,
    pub target_language: Option<String>,
    pub model_name: String,
    pub model_version: String,
    pub model_id: String,
    pub reason: String,
}

impl TranslationRuntimeState {
    pub(crate) fn disabled() -> Self {
        Self::default()
    }
}

pub(crate) fn resolve_source_language(
    model_source: ModelSource,
    pack_language: Option<&str>,
) -> SourceLanguage {
    match model_source {
        ModelSource::Managed { language } => SourceLanguage::Explicit(language.to_synth_language()),
        ModelSource::Custom => match pack_language
            .map(str::trim)
            .map(str::to_ascii_lowercase)
            .as_deref()
        {
            Some("en" | "eng" | "english") => SourceLanguage::Explicit(Language::ENGLISH),
            Some("ru" | "rus" | "russian") => SourceLanguage::Explicit(Language::RUSSIAN),
            _ => SourceLanguage::Auto,
        },
    }
}

pub(crate) fn resolve_translation_pair_from_source(
    source: SourceLanguage,
    target: TranslationLanguage,
) -> Option<LanguagePair> {
    let target_lang = target.to_synth_language();
    match source {
        SourceLanguage::Explicit(src) if src == target_lang => None,
        SourceLanguage::Explicit(src) => Some(LanguagePair {
            source: src,
            target: target_lang,
        }),
        SourceLanguage::Auto => {
            let inferred_source = match target {
                TranslationLanguage::Eng => Language::RUSSIAN,
                TranslationLanguage::Rus => Language::ENGLISH,
            };
            Some(LanguagePair {
                source: inferred_source,
                target: target_lang,
            })
        }
    }
}

pub(crate) fn resolve_translation_pair(
    model_source: ModelSource,
    pack_language: Option<&str>,
    target: Option<TranslationLanguage>,
) -> Option<LanguagePair> {
    let target = target?;
    let source = resolve_source_language(model_source, pack_language);
    resolve_translation_pair_from_source(source, target)
}

fn source_language_code(source: SourceLanguage) -> Option<String> {
    match source {
        SourceLanguage::Explicit(language) => Some(language.as_str().to_owned()),
        SourceLanguage::Auto => None,
    }
}

fn pair_matches_dto(pair: LanguagePair, dto: &PairDto) -> bool {
    dto.source == pair.source.as_str() && dto.target == pair.target.as_str()
}

fn parse_bytes(decimal: &str) -> u64 {
    decimal.parse().unwrap_or(0)
}

pub(crate) fn install_progress_to_translation_progress(
    origin: ModelProgressOrigin,
    pair: LanguagePair,
    model_id: &str,
    progress: &InstallProgressDto,
) -> TranslationModelProgress {
    let source = pair.source.as_str().to_owned();
    let target = pair.target.as_str().to_owned();
    let completed_files = progress.file_index as u32;
    let total_files = progress.file_count as u32;
    match progress.phase {
        InstallPhaseDto::Idle | InstallPhaseDto::Preparing => TranslationModelProgress {
            origin,
            source,
            target,
            stage: ModelProgressStage::Checking,
            model_name: model_id.to_owned(),
            downloaded_bytes: 0,
            total_bytes: 0,
            completed_files,
            total_files,
        },
        InstallPhaseDto::Downloading | InstallPhaseDto::RetryWaiting => {
            let total_bytes = parse_bytes(&progress.download_total);
            let completed = parse_bytes(&progress.completed_download_bytes);
            let current = parse_bytes(&progress.file_download_bytes);
            let downloaded_bytes = completed.saturating_add(current).min(total_bytes);
            TranslationModelProgress {
                origin,
                source,
                target,
                stage: ModelProgressStage::Downloading,
                model_name: model_id.to_owned(),
                downloaded_bytes,
                total_bytes,
                completed_files,
                total_files,
            }
        }
        InstallPhaseDto::Verifying
        | InstallPhaseDto::Decompressing
        | InstallPhaseDto::Publishing
        | InstallPhaseDto::Completed
        | InstallPhaseDto::Cancelled
        | InstallPhaseDto::Failed => {
            let total_bytes = parse_bytes(&progress.installed_total);
            let completed = parse_bytes(&progress.completed_installed_bytes);
            let downloaded_bytes = if progress.phase == InstallPhaseDto::Decompressing {
                completed
                    .saturating_add(parse_bytes(&progress.file_installed_bytes))
                    .min(total_bytes)
            } else {
                completed.min(total_bytes)
            };
            TranslationModelProgress {
                origin,
                source,
                target,
                stage: ModelProgressStage::Installing,
                model_name: model_id.to_owned(),
                downloaded_bytes,
                total_bytes,
                completed_files,
                total_files,
            }
        }
    }
}

pub(crate) fn evaluate_runtime_state(
    config: &TranslationConfig,
    source: SourceLanguage,
    phase: ServicePhase,
    service_error: Option<&str>,
    inventory: Option<&[InventoryDto]>,
    installation: Option<&InstallationDto>,
    startup_error: Option<&(LanguagePair, String)>,
) -> TranslationRuntimeState {
    let Some(target) = config.target_language else {
        return TranslationRuntimeState::disabled();
    };
    let target_lang = target.to_synth_language();
    let source_code = source_language_code(source);
    let target_code = Some(target.code().to_owned());

    match phase {
        ServicePhase::Initializing => return TranslationRuntimeState::disabled(),
        ServicePhase::Unavailable | ServicePhase::Shutdown => {
            return TranslationRuntimeState {
                status: TranslationRuntimeStatus::Unavailable,
                source_language: source_code,
                target_language: target_code,
                model_name: String::new(),
                model_version: String::new(),
                model_id: String::new(),
                reason: service_error
                    .unwrap_or("Translation service is unavailable.")
                    .to_owned(),
            };
        }
        ServicePhase::Releasing | ServicePhase::Paused => {
            return TranslationRuntimeState {
                status: TranslationRuntimeStatus::Paused,
                source_language: source_code,
                target_language: target_code,
                model_name: String::new(),
                model_version: String::new(),
                model_id: String::new(),
                reason: String::new(),
            };
        }
        ServicePhase::Ready => {}
    }

    if source == SourceLanguage::Explicit(target_lang) {
        return TranslationRuntimeState {
            status: TranslationRuntimeStatus::SameLanguage,
            source_language: source_code,
            target_language: target_code,
            model_name: String::new(),
            model_version: String::new(),
            model_id: String::new(),
            reason: String::new(),
        };
    }

    let Some(needed_pair) = resolve_translation_pair_from_source(source, target) else {
        return TranslationRuntimeState::disabled();
    };

    if let Some(active) = installation
        .filter(|inst| !inst.finished && pair_matches_dto(needed_pair, &inst.model.pair))
    {
        return TranslationRuntimeState {
            status: TranslationRuntimeStatus::Downloading,
            source_language: source_code,
            target_language: target_code,
            model_name: active.model.id.clone(),
            model_version: active.model.version.clone(),
            model_id: active.model.id.clone(),
            reason: String::new(),
        };
    }

    let installed_entry = inventory.and_then(|entries| {
        entries.iter().find(|entry| {
            matches!(entry.state, InstallationStateDto::PresentUnverified)
                && entry
                    .pair
                    .as_ref()
                    .is_some_and(|pair| pair_matches_dto(needed_pair, pair))
        })
    });

    if let Some(entry) = installed_entry {
        let (model_id, model_version) = entry
            .installed
            .as_ref()
            .map(|model| (model.id.clone(), model.version.clone()))
            .unwrap_or_default();
        return TranslationRuntimeState {
            status: TranslationRuntimeStatus::Ready,
            source_language: source_code,
            target_language: target_code,
            model_name: model_id.clone(),
            model_version,
            model_id,
            reason: String::new(),
        };
    }

    if let Some((_, reason)) = startup_error.filter(|(pair, _)| *pair == needed_pair) {
        return TranslationRuntimeState {
            status: TranslationRuntimeStatus::Unavailable,
            source_language: source_code,
            target_language: target_code,
            model_name: String::new(),
            model_version: String::new(),
            model_id: String::new(),
            reason: reason.clone(),
        };
    }

    TranslationRuntimeState {
        status: TranslationRuntimeStatus::ModelMissing,
        source_language: source_code,
        target_language: target_code,
        model_name: String::new(),
        model_version: String::new(),
        model_id: String::new(),
        reason: String::new(),
    }
}

pub(crate) fn segment_raw_text(segment: &TranscriptSegment) -> String {
    segment
        .items
        .iter()
        .map(|item| item.text.as_str())
        .collect::<Vec<_>>()
        .join("")
        .trim()
        .to_owned()
}

/// Split text into chunks bounded by `max_words`, preferring sentence boundaries,
/// then clause punctuation, then whitespace, to stay within fxtranslate's 128-token ceiling.
pub(crate) fn split_for_translation(text: &str, max_words: usize) -> Vec<String> {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return Vec::new();
    }
    let limit = max_words.max(1);
    if trimmed.split_whitespace().count() <= limit {
        return vec![trimmed.to_owned()];
    }

    let sentences = split_sentences(trimmed);
    let mut chunks = Vec::new();
    let mut current = String::new();
    let mut current_words = 0usize;

    for sentence in sentences {
        let sentence_words = sentence.split_whitespace().count();
        if sentence_words == 0 {
            continue;
        }
        if sentence_words > limit {
            if !current.is_empty() {
                chunks.push(std::mem::take(&mut current));
                current_words = 0;
            }
            chunks.extend(split_long_unit(&sentence, limit));
            continue;
        }
        if current_words > 0 && current_words + sentence_words > limit {
            chunks.push(std::mem::take(&mut current));
            current_words = 0;
        }
        if !current.is_empty() {
            current.push(' ');
        }
        current.push_str(&sentence);
        current_words += sentence_words;
    }

    if !current.is_empty() {
        chunks.push(current);
    }
    chunks
}

fn split_sentences(text: &str) -> Vec<String> {
    let mut result = Vec::new();
    let mut start = 0usize;
    let mut iter = text.char_indices().peekable();
    while let Some((_, ch)) = iter.next() {
        if matches!(ch, '.' | '!' | '?' | '…') {
            while let Some(&(_, next_ch)) = iter.peek() {
                if matches!(
                    next_ch,
                    '.' | '!' | '?' | '…' | '"' | '\'' | ')' | '»' | '”'
                ) {
                    iter.next();
                } else {
                    break;
                }
            }
            let end = iter.peek().map_or(text.len(), |&(next_idx, _)| next_idx);
            let next_is_boundary = iter
                .peek()
                .is_none_or(|&(_, next_ch)| next_ch.is_whitespace());
            if next_is_boundary {
                let piece = text[start..end].trim();
                if !piece.is_empty() {
                    result.push(piece.to_owned());
                }
                start = end;
            }
        }
    }
    let tail = text[start..].trim();
    if !tail.is_empty() {
        result.push(tail.to_owned());
    }
    result
}

fn split_long_unit(text: &str, max_words: usize) -> Vec<String> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() <= max_words {
        return vec![words.join(" ")];
    }

    let mut chunks = Vec::new();
    let mut idx = 0usize;
    while idx < words.len() {
        let remaining = words.len() - idx;
        if remaining <= max_words {
            chunks.push(words[idx..].join(" "));
            break;
        }
        let end = idx + max_words;
        let clause_break = (idx + max_words / 2..end)
            .rev()
            .find(|&pos| words[pos].ends_with([',', ';', ':', '—', '-']));
        let split_at = clause_break.map_or(end, |pos| pos + 1);
        chunks.push(words[idx..split_at].join(" "));
        idx = split_at;
    }
    chunks
}

fn bisect_words(text: &str) -> Option<(String, String)> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.len() < 2 {
        return None;
    }
    let mid = words.len() / 2;
    Some((words[..mid].join(" "), words[mid..].join(" ")))
}

enum CoordinatorCommand {
    Translate {
        run: RunControl,
        segment: TranscriptSegment,
        source: SourceLanguage,
        target: TranslationLanguage,
        timing_mode: TranslationTimingMode,
        publish_even_if_skipped: bool,
    },
    Reset,
}

#[derive(Clone)]
pub(crate) struct SubtitleTranslationCoordinator {
    tx: mpsc::UnboundedSender<CoordinatorCommand>,
    cached: Arc<Mutex<HashMap<String, (String, SegmentTranslation)>>>,
    config_notify: Arc<Notify>,
    startup_error: Arc<Mutex<Option<(LanguagePair, String)>>>,
}

impl SubtitleTranslationCoordinator {
    pub(crate) fn start(app: AppHandle) -> Self {
        let (tx, rx) = mpsc::unbounded_channel();
        let cached = Arc::new(Mutex::new(HashMap::new()));
        let config_notify = Arc::new(Notify::new());
        let startup_error = Arc::new(Mutex::new(None));

        let coordinator = Self {
            tx,
            cached: cached.clone(),
            config_notify: config_notify.clone(),
            startup_error: startup_error.clone(),
        };

        tauri::async_runtime::spawn(run_coordinator(
            app.clone(),
            rx,
            cached,
            config_notify.clone(),
        ));
        tauri::async_runtime::spawn(run_runtime_observer(app, config_notify, startup_error));

        coordinator
    }

    pub(crate) fn set_startup_error(&self, pair: LanguagePair, reason: String) {
        *self.startup_error.lock().unwrap_or_else(|e| e.into_inner()) = Some((pair, reason));
    }

    pub(crate) fn clear_startup_error(&self) {
        *self.startup_error.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub(crate) fn cached_translation(
        &self,
        segment_id: &str,
        target: TranslationLanguage,
    ) -> Option<SegmentTranslation> {
        let guard = self.cached.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .get(segment_id)
            .filter(|(code, _)| code == target.code())
            .map(|(_, translation)| translation.clone())
    }

    pub(crate) fn submit_segment(
        &self,
        run: RunControl,
        segment: TranscriptSegment,
        source: SourceLanguage,
        target: TranslationLanguage,
        timing_mode: TranslationTimingMode,
        publish_even_if_skipped: bool,
    ) {
        let _ = self.tx.send(CoordinatorCommand::Translate {
            run,
            segment,
            source,
            target,
            timing_mode,
            publish_even_if_skipped,
        });
    }

    pub(crate) fn reset(&self) {
        self.cached
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clear();
        let _ = self.tx.send(CoordinatorCommand::Reset);
    }

    pub(crate) fn notify_config_changed(&self) {
        self.config_notify.notify_one();
    }
}

pub(crate) fn notify_config_changed(app: &AppHandle) {
    if let Some(coordinator) = app.try_state::<SubtitleTranslationCoordinator>() {
        coordinator.notify_config_changed();
    }
}

pub(crate) fn set_startup_translation_error(app: &AppHandle, pair: LanguagePair, reason: String) {
    if let Some(coordinator) = app.try_state::<SubtitleTranslationCoordinator>() {
        coordinator.set_startup_error(pair, reason);
    }
}

pub(crate) fn clear_startup_translation_error(app: &AppHandle) {
    if let Some(coordinator) = app.try_state::<SubtitleTranslationCoordinator>() {
        coordinator.clear_startup_error();
    }
}

pub(crate) fn reset_subtitle_translations(app: &AppHandle) {
    if let Some(coordinator) = app.try_state::<SubtitleTranslationCoordinator>() {
        coordinator.reset();
    }
}

pub(crate) async fn ensure_translation_model(
    app: &AppHandle,
    pair: LanguagePair,
    origin: ModelProgressOrigin,
) -> Result<ModelDto, String> {
    let service = app.translation();
    let snapshot = service.initialize().await.map_err(|err| err.message)?;
    if snapshot.phase == ServicePhase::Paused {
        service.resume().await.map_err(|err| err.message)?;
    }

    let inventory = service.inventory().await.map_err(|err| err.message)?;
    if let Some(existing) = inventory.into_iter().find(|entry| {
        matches!(entry.state, InstallationStateDto::PresentUnverified)
            && entry
                .pair
                .as_ref()
                .is_some_and(|dto| pair_matches_dto(pair, dto))
    }) {
        if let Some(model) = existing.installed {
            return Ok(model);
        }
    }

    let _guard = TranslationProgressGuard::new(app.clone(), origin);
    publish_translation_model_progress(
        app,
        Some(TranslationModelProgress {
            origin,
            source: pair.source.as_str().to_owned(),
            target: pair.target.as_str().to_owned(),
            stage: ModelProgressStage::Checking,
            model_name: String::new(),
            downloaded_bytes: 0,
            total_bytes: 0,
            completed_files: 0,
            total_files: 0,
        }),
    );

    let mut rx = service.subscribe();
    let existing_install = rx.borrow_and_update().installation.clone();
    if let Some(active) = existing_install.filter(|inst| !inst.finished) {
        if pair_matches_dto(pair, &active.model.pair) {
            return await_installation(app, &mut rx, &active.id, pair, origin).await;
        }
        let _ = service.cancel_install(&active.id);
        let active_id = active.id.clone();
        loop {
            let current = rx.borrow_and_update().clone();
            if current.phase == ServicePhase::Shutdown {
                return Err("Translation service has shut down.".to_owned());
            }
            if !current
                .installation
                .as_ref()
                .is_some_and(|inst| inst.id == active_id && !inst.finished)
            {
                break;
            }
            if rx.changed().await.is_err() {
                return Err("Translation service stopped unexpectedly.".to_owned());
            }
        }
    }

    let plan = match service.plan_install(pair).await {
        Ok(plan) => plan,
        Err(_) => {
            service.refresh_catalog().await.map_err(|err| err.message)?;
            service
                .plan_install(pair)
                .await
                .map_err(|err| err.message)?
        }
    };

    let started = service
        .start_install(plan)
        .await
        .map_err(|err| err.message)?;
    publish_translation_model_progress(
        app,
        Some(install_progress_to_translation_progress(
            origin,
            pair,
            &started.model.id,
            &started.progress,
        )),
    );
    await_installation(app, &mut rx, &started.id, pair, origin).await
}

async fn await_installation(
    app: &AppHandle,
    rx: &mut tokio::sync::watch::Receiver<synth_translate::plugin::dto::ServiceSnapshot>,
    install_id: &str,
    pair: LanguagePair,
    origin: ModelProgressOrigin,
) -> Result<ModelDto, String> {
    loop {
        let snapshot = rx.borrow_and_update().clone();
        if snapshot.phase == ServicePhase::Shutdown {
            return Err("Translation service has shut down.".to_owned());
        }
        if let Some(installation) = snapshot
            .installation
            .as_ref()
            .filter(|inst| inst.id == install_id)
        {
            if installation.finished {
                if let Some(result) = &installation.result {
                    return Ok(result.model.clone());
                }
                let message = installation
                    .error
                    .as_ref()
                    .map(|err| err.message.clone())
                    .unwrap_or_else(|| "Translation model installation failed.".to_owned());
                return Err(message);
            }
            publish_translation_model_progress(
                app,
                Some(install_progress_to_translation_progress(
                    origin,
                    pair,
                    &installation.model.id,
                    &installation.progress,
                )),
            );
        }
        if rx.changed().await.is_err() {
            return Err("Translation service stopped unexpectedly.".to_owned());
        }
    }
}

pub(crate) fn spawn_startup_translation_sync(app: AppHandle) {
    let generation = app
        .state::<SettingsRuntime>()
        .current_translation_generation();
    tauri::async_runtime::spawn(async move {
        let app_state = app.state::<StateSyncer>().snapshot::<AppState>("app_state");
        let pack_language = current_pack_language(&app);
        let Some(pair) = resolve_translation_pair(
            app_state.model_source,
            pack_language.as_deref(),
            app_state.translation.target_language,
        ) else {
            return;
        };
        match ensure_translation_model(&app, pair, ModelProgressOrigin::Startup).await {
            Ok(_) => {
                if app
                    .state::<SettingsRuntime>()
                    .current_translation_generation()
                    != generation
                {
                    return;
                }
                clear_startup_translation_error(&app);
                notify_config_changed(&app);
            }
            Err(err) => {
                if app
                    .state::<SettingsRuntime>()
                    .current_translation_generation()
                    != generation
                {
                    return;
                }
                error!(
                    target: inbound::capture::HANDLED_TARGET,
                    source = %pair.source.as_str(),
                    target_lang = %pair.target.as_str(),
                    "startup translation model download failed: {}",
                    err
                );
                set_startup_translation_error(&app, pair, err);
                notify_config_changed(&app);
            }
        }
    });
}

async fn run_coordinator(
    app: AppHandle,
    mut rx: mpsc::UnboundedReceiver<CoordinatorCommand>,
    cached: Arc<Mutex<HashMap<String, (String, SegmentTranslation)>>>,
    config_notify: Arc<Notify>,
) {
    let mut active_jobs: HashMap<String, tokio::task::AbortHandle> = HashMap::new();
    let revisions = Arc::new(Mutex::new(HashMap::<String, u64>::new()));

    while let Some(command) = rx.recv().await {
        match command {
            CoordinatorCommand::Reset => {
                for (_, abort) in active_jobs.drain() {
                    abort.abort();
                }
                revisions.lock().unwrap_or_else(|e| e.into_inner()).clear();
                cached.lock().unwrap_or_else(|e| e.into_inner()).clear();
            }
            CoordinatorCommand::Translate {
                run,
                mut segment,
                source,
                target,
                timing_mode,
                publish_even_if_skipped,
            } => {
                let segment_id = segment.id.clone();
                if let Some(previous) = active_jobs.remove(&segment_id) {
                    previous.abort();
                }

                let revision = {
                    let mut rev_guard = revisions.lock().unwrap_or_else(|e| e.into_inner());
                    let entry = rev_guard.entry(segment_id.clone()).or_insert(0);
                    *entry += 1;
                    *entry
                };

                let task_app = app.clone();
                let task_cached = cached.clone();
                let task_revisions = revisions.clone();
                let task_notify = config_notify.clone();
                let task_segment_id = segment_id.clone();
                let debounce =
                    timing_mode == TranslationTimingMode::LivePartials && !segment.is_final;

                let handle = tokio::spawn(async move {
                    if debounce {
                        tokio::time::sleep(PARTIAL_DEBOUNCE).await;
                    }
                    if run.cancelled()
                        || !is_latest_revision(&task_revisions, &task_segment_id, revision)
                    {
                        return;
                    }

                    let raw_text = segment_raw_text(&segment);
                    if raw_text.is_empty() {
                        return;
                    }

                    let service = task_app.translation();
                    match translate_text_chunked(
                        &service,
                        &raw_text,
                        source,
                        target.to_synth_language(),
                    )
                    .await
                    {
                        Ok(ChunkOutcome::Translated(translation)) => {
                            if run.cancelled()
                                || !is_latest_revision(&task_revisions, &task_segment_id, revision)
                            {
                                return;
                            }
                            {
                                let mut guard =
                                    task_cached.lock().unwrap_or_else(|e| e.into_inner());
                                guard.insert(
                                    task_segment_id.clone(),
                                    (target.code().to_owned(), translation.clone()),
                                );
                            }
                            segment.translation = Some(translation);
                            task_app.state::<SessionRuntime>().publish(&run, || {
                                crate::publish_segment(&task_app, &segment);
                            });
                        }
                        Ok(ChunkOutcome::Skipped(reason)) => {
                            debug!(segment_id = %task_segment_id, ?reason, "subtitle translation skipped");
                            if matches!(
                                reason,
                                SkipReason::ModelNotInstalled(_)
                                    | SkipReason::SameAsTarget(_)
                                    | SkipReason::UnsupportedPair(_)
                            ) {
                                task_notify.notify_one();
                            }
                            if publish_even_if_skipped
                                && !run.cancelled()
                                && is_latest_revision(&task_revisions, &task_segment_id, revision)
                            {
                                segment.translation = None;
                                task_app.state::<SessionRuntime>().publish(&run, || {
                                    crate::publish_segment(&task_app, &segment);
                                });
                            }
                        }
                        Err(error) => {
                            if matches!(
                                error.code,
                                ErrorCode::Cancelled | ErrorCode::Paused | ErrorCode::NotReady
                            ) {
                                debug!(segment_id = %task_segment_id, code = ?error.code, "subtitle translation deferred");
                            } else {
                                warn!(segment_id = %task_segment_id, code = ?error.code, message = %error.message, "subtitle translation failed");
                            }
                            if matches!(
                                error.code,
                                ErrorCode::Paused
                                    | ErrorCode::Unavailable
                                    | ErrorCode::Shutdown
                                    | ErrorCode::NotInstalled
                            ) {
                                task_notify.notify_one();
                            }
                            if publish_even_if_skipped
                                && !run.cancelled()
                                && is_latest_revision(&task_revisions, &task_segment_id, revision)
                            {
                                segment.translation = None;
                                task_app.state::<SessionRuntime>().publish(&run, || {
                                    crate::publish_segment(&task_app, &segment);
                                });
                            }
                        }
                    }
                });

                active_jobs.insert(segment_id, handle.abort_handle());
            }
        }
    }

    for (_, abort) in active_jobs.drain() {
        abort.abort();
    }
}

fn is_latest_revision(
    revisions: &Mutex<HashMap<String, u64>>,
    segment_id: &str,
    revision: u64,
) -> bool {
    revisions
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .get(segment_id)
        .copied()
        == Some(revision)
}

enum ChunkOutcome {
    Translated(SegmentTranslation),
    Skipped(SkipReason),
}

async fn translate_text_chunked(
    service: &Arc<TranslationService>,
    text: &str,
    source: SourceLanguage,
    target: Language,
) -> Result<ChunkOutcome, ServiceError> {
    let chunks = split_for_translation(text, DEFAULT_CHUNK_MAX_WORDS);
    if chunks.is_empty() {
        return Ok(ChunkOutcome::Skipped(SkipReason::BlankInput));
    }

    let mut translated_parts = Vec::with_capacity(chunks.len());
    let mut resolved_source = match source {
        SourceLanguage::Explicit(lang) => Some(lang),
        SourceLanguage::Auto => None,
    };
    let mut model_id = String::new();

    for chunk in chunks {
        let effective_source = resolved_source
            .map(SourceLanguage::Explicit)
            .unwrap_or(SourceLanguage::Auto);
        match translate_chunk_with_bisect(service, &chunk, effective_source, target).await? {
            ChunkOutcome::Translated(part) => {
                if resolved_source.is_none() {
                    resolved_source = part.source_language.parse().ok();
                }
                if model_id.is_empty() {
                    model_id = part.model_id;
                }
                if !part.text.trim().is_empty() {
                    translated_parts.push(part.text.trim().to_owned());
                }
            }
            ChunkOutcome::Skipped(reason) => {
                if translated_parts.is_empty() {
                    return Ok(ChunkOutcome::Skipped(reason));
                }
                translated_parts.push(chunk);
            }
        }
    }

    if translated_parts.is_empty() {
        return Ok(ChunkOutcome::Skipped(SkipReason::BlankInput));
    }

    Ok(ChunkOutcome::Translated(SegmentTranslation {
        text: translated_parts.join(" "),
        source_language: resolved_source
            .map(|lang| lang.as_str().to_owned())
            .unwrap_or_default(),
        target_language: target.as_str().to_owned(),
        model_id,
    }))
}

async fn translate_chunk_with_bisect(
    service: &Arc<TranslationService>,
    initial: &str,
    source: SourceLanguage,
    target: Language,
) -> Result<ChunkOutcome, ServiceError> {
    let mut stack = vec![initial.to_owned()];
    let mut parts = Vec::new();
    let mut resolved_source = match source {
        SourceLanguage::Explicit(lang) => Some(lang),
        SourceLanguage::Auto => None,
    };
    let mut model_id = String::new();

    while let Some(piece) = stack.pop() {
        let request = TranslationRequest {
            text: piece.clone(),
            source: resolved_source
                .map(SourceLanguage::Explicit)
                .unwrap_or(SourceLanguage::Auto),
            target,
            detection_policy: DetectionPolicy::ReliableOnly,
        };
        let ticket = service.submit(request).await?;
        match ticket.result().await {
            Ok(TranslationOutcome::Translated(result)) => {
                if resolved_source.is_none() {
                    resolved_source = Some(result.source);
                }
                if model_id.is_empty() {
                    model_id = result.model_id;
                }
                parts.push(result.text.trim().to_owned());
            }
            Ok(TranslationOutcome::Skipped(reason)) => {
                if parts.is_empty() && stack.is_empty() {
                    return Ok(ChunkOutcome::Skipped(reason));
                }
                parts.push(piece);
            }
            Err(error) if error.code == ErrorCode::InputTooLong => {
                if let Some((left, right)) = bisect_words(&piece) {
                    stack.push(right);
                    stack.push(left);
                } else {
                    return Err(error);
                }
            }
            Err(error) => return Err(error),
        }
    }

    Ok(ChunkOutcome::Translated(SegmentTranslation {
        text: parts.join(" "),
        source_language: resolved_source
            .map(|lang| lang.as_str().to_owned())
            .unwrap_or_default(),
        target_language: target.as_str().to_owned(),
        model_id,
    }))
}

async fn run_runtime_observer(
    app: AppHandle,
    config_notify: Arc<Notify>,
    startup_error: Arc<Mutex<Option<(LanguagePair, String)>>>,
) {
    let service = app.translation();
    let mut rx = service.subscribe();
    let mut last_published: Option<TranslationRuntimeState> = None;

    loop {
        let snapshot = rx.borrow_and_update().clone();
        if snapshot.phase == ServicePhase::Shutdown {
            break;
        }

        let app_state = app.state::<StateSyncer>().snapshot::<AppState>("app_state");
        let pack_language = current_pack_language(&app);
        let source = resolve_source_language(app_state.model_source, pack_language.as_deref());
        let inventory = if app_state.translation.target_language.is_some()
            && snapshot.phase == ServicePhase::Ready
        {
            service.inventory().await.ok()
        } else {
            None
        };
        let startup_err_snapshot = startup_error
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .clone();
        let next = evaluate_runtime_state(
            &app_state.translation,
            source,
            snapshot.phase,
            snapshot.error.as_ref().map(|err| err.message.as_str()),
            inventory.as_deref(),
            snapshot.installation.as_ref(),
            startup_err_snapshot.as_ref(),
        );

        if last_published.as_ref() != Some(&next) {
            publish_translation_runtime(&app, next.clone());
            last_published = Some(next);
        }

        tokio::select! {
            changed = rx.changed() => {
                if changed.is_err() {
                    break;
                }
            }
            _ = config_notify.notified() => {}
        }
    }
}

pub(crate) fn current_pack_language(app: &AppHandle) -> Option<String> {
    let engine_ref = app.try_state::<SharedAsrEngine>()?;
    let guard = engine_ref.try_lock().ok()?;
    guard
        .as_ref()
        .and_then(|engine| engine.pack().language.clone())
}

fn publish_translation_runtime(app: &AppHandle, runtime: TranslationRuntimeState) {
    let syncer = app.state::<StateSyncer>();
    let internal_ref = syncer.get::<InternalState>("internal_state");
    {
        let mut internal = internal_ref.lock().unwrap();
        internal.translation_runtime = runtime;
    }
    drop(internal_ref);
    let snapshot = syncer.snapshot::<InternalState>("internal_state");
    syncer.update("internal_state", snapshot.clone(), true);
    if let Some(ws) = app.try_state::<WebsocketManager>() {
        let response =
            WebsocketManager::to_ws_response("internal_state_update".to_owned(), snapshot);
        if let Ok(message) = serde_json::to_string(&response) {
            ws.inner().clone().broadcast(message);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::{ModelLanguage, TranslationOverlayMode};
    use synth_translate::plugin::dto::PairDto;

    fn installed_entry(source: &str, target: &str) -> InventoryDto {
        InventoryDto {
            directory: format!("{source}-{target}"),
            pair: Some(PairDto {
                source: source.to_owned(),
                target: target.to_owned(),
            }),
            state: InstallationStateDto::PresentUnverified,
            installed: Some(ModelDto {
                id: format!("mozilla-v3.0-{source}-{target}"),
                pair: PairDto {
                    source: source.to_owned(),
                    target: target.to_owned(),
                },
                version: "3.0".to_owned(),
                architecture: "base".to_owned(),
                catalog_sha256: "a".repeat(64),
                download_bytes: "35000000".to_owned(),
                installed_bytes: "43000000".to_owned(),
            }),
            matches_current_catalog: Some(true),
            detail: None,
        }
    }

    fn active_installation(source: &str, target: &str) -> InstallationDto {
        InstallationDto {
            id: "install-1".to_owned(),
            model: ModelDto {
                id: format!("mozilla-v3.0-{source}-{target}"),
                pair: PairDto {
                    source: source.to_owned(),
                    target: target.to_owned(),
                },
                version: "3.0".to_owned(),
                architecture: "base".to_owned(),
                catalog_sha256: "a".repeat(64),
                download_bytes: "35000000".to_owned(),
                installed_bytes: "43000000".to_owned(),
            },
            progress: InstallProgressDto {
                phase: InstallPhaseDto::Downloading,
                filename: Some("model.intgemm.alphas.bin.zst".to_owned()),
                file_index: 1,
                file_count: 3,
                attempt: 1,
                max_attempts: 3,
                file_download_bytes: "5000000".to_owned(),
                file_download_total: "20000000".to_owned(),
                completed_download_bytes: "10000000".to_owned(),
                download_total: "35000000".to_owned(),
                file_installed_bytes: "0".to_owned(),
                file_installed_total: "25000000".to_owned(),
                completed_installed_bytes: "12000000".to_owned(),
                installed_total: "43000000".to_owned(),
                reused_bytes: "0".to_owned(),
                network_bytes: "15000000".to_owned(),
                detail: None,
            },
            finished: false,
            result: None,
            error: None,
        }
    }

    fn enabled_config(target: TranslationLanguage) -> TranslationConfig {
        TranslationConfig {
            target_language: Some(target),
            overlay_mode: TranslationOverlayMode::BilingualStacked,
            timing_mode: TranslationTimingMode::LivePartials,
        }
    }

    #[test]
    fn resolves_source_language_from_managed_and_custom_packs() {
        assert_eq!(
            resolve_source_language(
                ModelSource::Managed {
                    language: ModelLanguage::En
                },
                None
            ),
            SourceLanguage::Explicit(Language::ENGLISH)
        );
        assert_eq!(
            resolve_source_language(
                ModelSource::Managed {
                    language: ModelLanguage::Ru
                },
                None
            ),
            SourceLanguage::Explicit(Language::RUSSIAN)
        );
        assert_eq!(
            resolve_source_language(ModelSource::Custom, Some("ru")),
            SourceLanguage::Explicit(Language::RUSSIAN)
        );
        assert_eq!(
            resolve_source_language(ModelSource::Custom, Some("eng")),
            SourceLanguage::Explicit(Language::ENGLISH)
        );
        assert_eq!(
            resolve_source_language(ModelSource::Custom, Some("fr")),
            SourceLanguage::Auto
        );
        assert_eq!(
            resolve_source_language(ModelSource::Custom, None),
            SourceLanguage::Auto
        );
    }

    #[test]
    fn resolves_translation_pair_across_managed_and_custom_sources() {
        assert_eq!(
            resolve_translation_pair(
                ModelSource::Managed {
                    language: ModelLanguage::En
                },
                None,
                None
            ),
            None
        );
        assert_eq!(
            resolve_translation_pair(
                ModelSource::Managed {
                    language: ModelLanguage::En
                },
                None,
                Some(TranslationLanguage::Eng)
            ),
            None
        );
        assert_eq!(
            resolve_translation_pair(
                ModelSource::Managed {
                    language: ModelLanguage::En
                },
                None,
                Some(TranslationLanguage::Rus)
            ),
            Some(LanguagePair {
                source: Language::ENGLISH,
                target: Language::RUSSIAN
            })
        );
        assert_eq!(
            resolve_translation_pair(
                ModelSource::Managed {
                    language: ModelLanguage::Ru
                },
                None,
                Some(TranslationLanguage::Eng)
            ),
            Some(LanguagePair {
                source: Language::RUSSIAN,
                target: Language::ENGLISH
            })
        );
        assert_eq!(
            resolve_translation_pair(ModelSource::Custom, None, Some(TranslationLanguage::Rus)),
            Some(LanguagePair {
                source: Language::ENGLISH,
                target: Language::RUSSIAN
            })
        );
        assert_eq!(
            resolve_translation_pair(ModelSource::Custom, None, Some(TranslationLanguage::Eng)),
            Some(LanguagePair {
                source: Language::RUSSIAN,
                target: Language::ENGLISH
            })
        );
    }

    #[test]
    fn maps_install_progress_bytes_and_stages() {
        let pair = LanguagePair {
            source: Language::ENGLISH,
            target: Language::RUSSIAN,
        };
        let inst = active_installation("eng", "rus");
        let downloading = install_progress_to_translation_progress(
            ModelProgressOrigin::Apply,
            pair,
            &inst.model.id,
            &inst.progress,
        );
        assert_eq!(downloading.stage, ModelProgressStage::Downloading);
        assert_eq!(downloading.downloaded_bytes, 15_000_000);
        assert_eq!(downloading.total_bytes, 35_000_000);

        let mut decompress = inst.progress.clone();
        decompress.phase = InstallPhaseDto::Decompressing;
        decompress.file_installed_bytes = "8000000".to_owned();
        let installing = install_progress_to_translation_progress(
            ModelProgressOrigin::Startup,
            pair,
            &inst.model.id,
            &decompress,
        );
        assert_eq!(installing.stage, ModelProgressStage::Installing);
        assert_eq!(installing.downloaded_bytes, 20_000_000);
        assert_eq!(installing.total_bytes, 43_000_000);
    }

    #[test]
    fn evaluates_runtime_state_across_service_phases_and_inventory() {
        let disabled = evaluate_runtime_state(
            &TranslationConfig::default(),
            SourceLanguage::Explicit(Language::ENGLISH),
            ServicePhase::Ready,
            None,
            None,
            None,
            None,
        );
        assert_eq!(disabled.status, TranslationRuntimeStatus::Disabled);

        let same_lang = evaluate_runtime_state(
            &enabled_config(TranslationLanguage::Eng),
            SourceLanguage::Explicit(Language::ENGLISH),
            ServicePhase::Ready,
            None,
            Some(&[]),
            None,
            None,
        );
        assert_eq!(same_lang.status, TranslationRuntimeStatus::SameLanguage);

        let downloading = evaluate_runtime_state(
            &enabled_config(TranslationLanguage::Rus),
            SourceLanguage::Explicit(Language::ENGLISH),
            ServicePhase::Ready,
            None,
            Some(&[]),
            Some(&active_installation("eng", "rus")),
            None,
        );
        assert_eq!(downloading.status, TranslationRuntimeStatus::Downloading);
        assert_eq!(downloading.model_version, "3.0");

        let missing = evaluate_runtime_state(
            &enabled_config(TranslationLanguage::Rus),
            SourceLanguage::Explicit(Language::ENGLISH),
            ServicePhase::Ready,
            None,
            Some(&[installed_entry("rus", "eng")]),
            None,
            None,
        );
        assert_eq!(missing.status, TranslationRuntimeStatus::ModelMissing);

        let startup_failed = evaluate_runtime_state(
            &enabled_config(TranslationLanguage::Rus),
            SourceLanguage::Explicit(Language::ENGLISH),
            ServicePhase::Ready,
            None,
            Some(&[]),
            None,
            Some(&(
                LanguagePair {
                    source: Language::ENGLISH,
                    target: Language::RUSSIAN,
                },
                "offline".to_owned(),
            )),
        );
        assert_eq!(startup_failed.status, TranslationRuntimeStatus::Unavailable);
        assert_eq!(startup_failed.reason, "offline");

        let ready = evaluate_runtime_state(
            &enabled_config(TranslationLanguage::Rus),
            SourceLanguage::Explicit(Language::ENGLISH),
            ServicePhase::Ready,
            None,
            Some(&[installed_entry("eng", "rus")]),
            None,
            None,
        );
        assert_eq!(ready.status, TranslationRuntimeStatus::Ready);
        assert_eq!(ready.model_version, "3.0");
        assert_eq!(ready.model_id, "mozilla-v3.0-eng-rus");

        let auto_ready = evaluate_runtime_state(
            &enabled_config(TranslationLanguage::Eng),
            SourceLanguage::Auto,
            ServicePhase::Ready,
            None,
            Some(&[installed_entry("rus", "eng")]),
            None,
            None,
        );
        assert_eq!(auto_ready.status, TranslationRuntimeStatus::Ready);

        let paused = evaluate_runtime_state(
            &enabled_config(TranslationLanguage::Rus),
            SourceLanguage::Explicit(Language::ENGLISH),
            ServicePhase::Paused,
            None,
            None,
            None,
            None,
        );
        assert_eq!(paused.status, TranslationRuntimeStatus::Paused);

        let unavailable = evaluate_runtime_state(
            &enabled_config(TranslationLanguage::Rus),
            SourceLanguage::Explicit(Language::ENGLISH),
            ServicePhase::Unavailable,
            Some("store locked"),
            None,
            None,
            None,
        );
        assert_eq!(unavailable.status, TranslationRuntimeStatus::Unavailable);
        assert_eq!(unavailable.reason, "store locked");
    }

    #[test]
    fn splits_long_text_on_sentences_and_clauses_within_word_limit() {
        assert!(split_for_translation("   ", 10).is_empty());
        assert_eq!(
            split_for_translation("Hello world.", 10),
            vec!["Hello world."]
        );

        let text = "First sentence here. Second sentence here! Third sentence is also here?";
        let chunks = split_for_translation(text, 6);
        assert_eq!(
            chunks,
            vec![
                "First sentence here. Second sentence here!",
                "Third sentence is also here?"
            ]
        );

        let long_clause = "one two three, four five six, seven eight nine ten eleven twelve";
        let clause_chunks = split_for_translation(long_clause, 6);
        assert!(clause_chunks
            .iter()
            .all(|c| c.split_whitespace().count() <= 6));
        assert_eq!(clause_chunks.join(" "), long_clause);
    }

    #[test]
    fn bisect_words_halves_multiword_chunks_and_stops_at_single_word() {
        assert_eq!(bisect_words("single"), None);
        assert_eq!(
            bisect_words("one two three four"),
            Some(("one two".to_owned(), "three four".to_owned()))
        );
    }
}
