use std::sync::{
    atomic::{AtomicU64, Ordering},
    Mutex,
};

use scrybe_core::{
    asr::{ModelPackSpec, SherpaStreamingEngine, StreamingConfig},
    devices::AudioDevice,
    segments::SegmentationConfig,
};
use serde::{Deserialize, Serialize};
use synth_translate::plugin::{dto::InstallationStateDto, TranslationExt};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;
use tracing::warn;

use crate::{
    models::{ModelPackProgress, ModelStore},
    types::{AppState, ModelLanguage, ModelSource, TranslationConfig},
    AsrRuntimeState, InternalState, SessionRuntime, SharedAsrEngine, StateSyncer,
    StateSyncerConfig, WebsocketManager,
};

#[derive(Default)]
pub struct SettingsRuntime {
    pub operation: Mutex<()>,
    pub commit: Mutex<()>,
    pub generation: AtomicU64,
    pub translation_generation: AtomicU64,
    pub active_model_progress: Mutex<Option<ModelProgress>>,
    pub active_translation_progress: Mutex<Option<TranslationModelProgress>>,
}

impl SettingsRuntime {
    pub fn current_generation(&self) -> u64 {
        self.generation.load(Ordering::SeqCst)
    }

    pub fn bump_generation(&self) -> u64 {
        self.generation.fetch_add(1, Ordering::SeqCst) + 1
    }

    pub fn current_translation_generation(&self) -> u64 {
        self.translation_generation.load(Ordering::SeqCst)
    }

    pub fn bump_translation_generation(&self) -> u64 {
        self.translation_generation.fetch_add(1, Ordering::SeqCst) + 1
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct SettingsValues {
    pub current_device: AudioDevice,
    pub segmentation: SegmentationConfig,
    pub transcription_settings: StreamingConfig,
    pub translation: TranslationConfig,
}

impl From<&AppState> for SettingsValues {
    fn from(state: &AppState) -> Self {
        Self {
            current_device: state.current_device.clone(),
            segmentation: state.segmentation.clone(),
            transcription_settings: state.transcription_settings.clone(),
            translation: state.translation.clone(),
        }
    }
}

impl SettingsValues {
    pub fn write_to(&self, state: &mut AppState) {
        state.current_device = self.current_device.clone();
        state.segmentation = self.segmentation.clone();
        state.transcription_settings = self.transcription_settings.clone();
        state.translation = self.translation.clone();
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct SettingsSnapshot {
    pub values: SettingsValues,
    pub model_source: ModelSource,
    pub model_path: String,
}

impl From<&AppState> for SettingsSnapshot {
    fn from(state: &AppState) -> Self {
        Self {
            values: SettingsValues::from(state),
            model_source: state.model_source,
            model_path: state.model_path.clone(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModelSelection {
    Managed { language: ModelLanguage },
    Custom { path: String },
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct SettingsRequest {
    pub values: SettingsValues,
    pub model: Option<ModelSelection>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum SettingsErrorKind {
    Busy,
    ModelBusy,
    Running,
    InvalidDevice,
    InvalidValue,
    Download,
    TranslationDownload,
    ModelLoad,
    Save,
    Internal,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct SettingsError {
    pub kind: SettingsErrorKind,
    pub details: String,
}

impl SettingsError {
    fn new(kind: SettingsErrorKind, details: impl ToString) -> Self {
        Self {
            kind,
            details: details.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelProgressStage {
    Checking,
    Downloading,
    Installing,
    Loading,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum ModelProgressOrigin {
    Startup,
    Apply,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct ModelProgress {
    pub origin: ModelProgressOrigin,
    pub target: ModelSelection,
    pub stage: ModelProgressStage,
    pub model_name: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub completed_files: u32,
    pub total_files: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CachedLanguageModel {
    pub language: ModelLanguage,
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct CachedTranslationModel {
    pub source: String,
    pub target: String,
    pub name: String,
    pub version: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, specta::Type)]
pub struct TranslationModelProgress {
    pub origin: ModelProgressOrigin,
    pub source: String,
    pub target: String,
    pub stage: ModelProgressStage,
    pub model_name: String,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub completed_files: u32,
    pub total_files: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct ModelStatusSnapshot {
    pub cached_languages: Vec<CachedLanguageModel>,
    pub active_progress: Option<ModelProgress>,
    pub cached_translation_models: Vec<CachedTranslationModel>,
    pub active_translation_progress: Option<TranslationModelProgress>,
}

pub(crate) fn pack_progress_to_model_progress(
    origin: ModelProgressOrigin,
    language: ModelLanguage,
    progress: ModelPackProgress,
) -> ModelProgress {
    let target = ModelSelection::Managed { language };
    match progress {
        ModelPackProgress::Checking => ModelProgress {
            origin,
            target,
            stage: ModelProgressStage::Checking,
            model_name: String::new(),
            downloaded_bytes: 0,
            total_bytes: 0,
            completed_files: 0,
            total_files: 0,
        },
        ModelPackProgress::Downloading {
            model_name,
            downloaded_bytes,
            total_bytes,
            completed_files,
            total_files,
        } => ModelProgress {
            origin,
            target,
            stage: ModelProgressStage::Downloading,
            model_name,
            downloaded_bytes,
            total_bytes,
            completed_files,
            total_files,
        },
        ModelPackProgress::Installing {
            model_name,
            processed_bytes,
            total_bytes,
            completed_files,
            total_files,
        } => ModelProgress {
            origin,
            target,
            stage: ModelProgressStage::Installing,
            model_name,
            downloaded_bytes: processed_bytes,
            total_bytes,
            completed_files,
            total_files,
        },
    }
}

pub(crate) fn publish_model_progress(app: &AppHandle, progress: Option<ModelProgress>) {
    if let Some(runtime) = app.try_state::<SettingsRuntime>() {
        *runtime.active_model_progress.lock().unwrap() = progress.clone();
    }
    let _ = app.emit("model_progress", &progress);
}

pub(crate) fn clear_model_progress_for(app: &AppHandle, origin: ModelProgressOrigin) {
    let should_clear = if let Some(runtime) = app.try_state::<SettingsRuntime>() {
        let mut guard = runtime.active_model_progress.lock().unwrap();
        if guard.as_ref().is_some_and(|item| item.origin == origin) {
            *guard = None;
            true
        } else {
            false
        }
    } else {
        false
    };
    if should_clear {
        let _ = app.emit("model_progress", Option::<ModelProgress>::None);
    }
}

pub(crate) struct ModelProgressGuard {
    app: AppHandle,
    origin: ModelProgressOrigin,
}

impl ModelProgressGuard {
    pub(crate) fn new(app: AppHandle, origin: ModelProgressOrigin) -> Self {
        Self { app, origin }
    }
}

impl Drop for ModelProgressGuard {
    fn drop(&mut self) {
        clear_model_progress_for(&self.app, self.origin);
    }
}

pub(crate) fn publish_translation_model_progress(
    app: &AppHandle,
    progress: Option<TranslationModelProgress>,
) {
    if let Some(runtime) = app.try_state::<SettingsRuntime>() {
        *runtime.active_translation_progress.lock().unwrap() = progress.clone();
    }
    let _ = app.emit("translation_model_progress", &progress);
}

pub(crate) fn clear_translation_model_progress_for(app: &AppHandle, origin: ModelProgressOrigin) {
    let should_clear = if let Some(runtime) = app.try_state::<SettingsRuntime>() {
        let mut guard = runtime.active_translation_progress.lock().unwrap();
        if guard.as_ref().is_some_and(|item| item.origin == origin) {
            *guard = None;
            true
        } else {
            false
        }
    } else {
        false
    };
    if should_clear {
        let _ = app.emit(
            "translation_model_progress",
            Option::<TranslationModelProgress>::None,
        );
    }
}

pub(crate) struct TranslationProgressGuard {
    app: AppHandle,
    origin: ModelProgressOrigin,
}

impl TranslationProgressGuard {
    pub(crate) fn new(app: AppHandle, origin: ModelProgressOrigin) -> Self {
        Self { app, origin }
    }
}

impl Drop for TranslationProgressGuard {
    fn drop(&mut self) {
        clear_translation_model_progress_for(&self.app, self.origin);
    }
}

#[derive(Clone, Debug)]
struct ResolvedModel {
    source: ModelSource,
    path: String,
    id: String,
    name: String,
    version: String,
    prunable: Option<(ModelLanguage, String)>,
}

struct PreparedChange<M> {
    snapshot: SettingsSnapshot,
    model: Option<M>,
    prunable: Option<(ModelLanguage, String)>,
}

fn prepare_change<M>(
    request: SettingsRequest,
    current: &SettingsSnapshot,
    running: bool,
    has_loaded_engine: bool,
    resolve: impl FnOnce(ModelSelection) -> Result<ResolvedModel, SettingsError>,
    load: impl FnOnce(&ResolvedModel, &StreamingConfig) -> Result<M, SettingsError>,
) -> Result<PreparedChange<M>, SettingsError> {
    if let Err(message) = request.values.segmentation.validate() {
        return Err(SettingsError::new(SettingsErrorKind::InvalidValue, message));
    }
    let streaming_changed =
        request.values.transcription_settings != current.values.transcription_settings;
    if running
        && (request.model.is_some()
            || streaming_changed
            || request.values.current_device.id != current.values.current_device.id)
    {
        return Err(SettingsError::new(
            SettingsErrorKind::Running,
            "Stop captions before changing the audio source, model, or streaming settings.",
        ));
    }
    let resolved = match request.model {
        Some(selection) => resolve(selection)?,
        None => ResolvedModel {
            source: current.model_source,
            path: current.model_path.clone(),
            id: String::new(),
            name: String::new(),
            version: String::new(),
            prunable: None,
        },
    };
    let needs_reload = !resolved.path.is_empty()
        && (resolved.path != current.model_path || streaming_changed || !has_loaded_engine);
    let model = if needs_reload {
        Some(load(&resolved, &request.values.transcription_settings)?)
    } else {
        None
    };
    Ok(PreparedChange {
        snapshot: SettingsSnapshot {
            values: request.values,
            model_source: resolved.source,
            model_path: resolved.path,
        },
        model,
        prunable: resolved.prunable,
    })
}

struct PreparedModel {
    engine: SherpaStreamingEngine,
    runtime: AsrRuntimeState,
}

fn resolve_selection(
    app: &AppHandle,
    store: &ModelStore,
    selection: ModelSelection,
) -> Result<ResolvedModel, SettingsError> {
    match selection {
        ModelSelection::Managed { language } => {
            let installed = match tauri::async_runtime::block_on(store.ensure_latest_pack(
                language,
                |pack_progress| {
                    publish_model_progress(
                        app,
                        Some(pack_progress_to_model_progress(
                            ModelProgressOrigin::Apply,
                            language,
                            pack_progress,
                        )),
                    );
                },
            )) {
                Ok(pack) => (pack, true),
                Err(error) => {
                    if let Some(cached) = store.resolve_cached_pack(language) {
                        warn!(
                            language = %language.code(),
                            path = %cached.path.display(),
                            "failed to fetch latest catalog pack ({error}); falling back to cached pack"
                        );
                        (cached, false)
                    } else {
                        return Err(SettingsError::new(SettingsErrorKind::Download, error));
                    }
                }
            };
            let (pack, can_prune) = installed;
            Ok(ResolvedModel {
                source: ModelSource::Managed { language },
                path: pack.path.to_string_lossy().into_owned(),
                id: pack.id,
                name: pack.name,
                version: pack.version,
                prunable: can_prune.then_some((language, pack.dir_name)),
            })
        }
        ModelSelection::Custom { path } => {
            let trimmed = path.trim();
            if trimmed.is_empty() {
                return Err(SettingsError::new(
                    SettingsErrorKind::ModelLoad,
                    "Choose a sherpa-onnx model pack directory.",
                ));
            }
            let spec = ModelPackSpec::detect(trimmed)
                .map_err(|error| SettingsError::new(SettingsErrorKind::ModelLoad, error))?;
            Ok(ResolvedModel {
                source: ModelSource::Custom,
                path: trimmed.to_owned(),
                id: String::new(),
                name: spec.name,
                version: String::new(),
                prunable: None,
            })
        }
    }
}

fn prepare_model(
    app: &AppHandle,
    store: &ModelStore,
    resolved: &ResolvedModel,
    config: &StreamingConfig,
) -> Result<PreparedModel, SettingsError> {
    let target = match resolved.source {
        ModelSource::Managed { language } => ModelSelection::Managed { language },
        ModelSource::Custom => ModelSelection::Custom {
            path: resolved.path.clone(),
        },
    };
    publish_model_progress(
        app,
        Some(ModelProgress {
            origin: ModelProgressOrigin::Apply,
            target: target.clone(),
            stage: ModelProgressStage::Loading,
            model_name: resolved.name.clone(),
            downloaded_bytes: 0,
            total_bytes: 0,
            completed_files: 0,
            total_files: 0,
        }),
    );
    let pack = ModelPackSpec::detect(&resolved.path)
        .map_err(|error| SettingsError::new(SettingsErrorKind::ModelLoad, error))?;
    let (model_id, model_name, model_version) = if !resolved.name.is_empty() {
        (
            resolved.id.clone(),
            resolved.name.clone(),
            resolved.version.clone(),
        )
    } else if matches!(resolved.source, ModelSource::Managed { .. }) {
        store
            .read_pack_metadata(std::path::Path::new(&resolved.path))
            .unwrap_or_else(|| (String::new(), pack.name.clone(), String::new()))
    } else {
        (String::new(), pack.name.clone(), String::new())
    };
    if resolved.name.is_empty() && !model_name.is_empty() {
        publish_model_progress(
            app,
            Some(ModelProgress {
                origin: ModelProgressOrigin::Apply,
                target,
                stage: ModelProgressStage::Loading,
                model_name: model_name.clone(),
                downloaded_bytes: 0,
                total_bytes: 0,
                completed_files: 0,
                total_files: 0,
            }),
        );
    }
    let provider = config.provider.clone();
    let engine = SherpaStreamingEngine::new(pack, config.clone())
        .map_err(|error| SettingsError::new(SettingsErrorKind::ModelLoad, error))?;
    Ok(PreparedModel {
        engine,
        runtime: AsrRuntimeState::ready(provider, model_name, model_version, model_id),
    })
}

fn try_settings_manager<T>(
    manager: &Mutex<T>,
) -> Result<std::sync::MutexGuard<'_, T>, SettingsError> {
    manager.try_lock().map_err(|_| {
        SettingsError::new(
            SettingsErrorKind::ModelBusy,
            "The transcription engine is still busy. Try again, or restart Scrybe if it continues.",
        )
    })
}

fn apply(app: &AppHandle, mut request: SettingsRequest) -> Result<SettingsSnapshot, SettingsError> {
    let runtime = app.state::<SettingsRuntime>();
    let _operation = runtime.operation.try_lock().map_err(|_| {
        SettingsError::new(
            SettingsErrorKind::Busy,
            "Another settings operation is in progress.",
        )
    })?;
    if request.model.is_some() {
        runtime.bump_generation();
    }
    let syncer = app.state::<StateSyncer>();
    let current = SettingsSnapshot::from(&syncer.snapshot::<AppState>("app_state"));
    if request.model.is_some()
        || request.values.translation.target_language != current.values.translation.target_language
    {
        runtime.bump_translation_generation();
    }
    let internal = syncer.snapshot::<InternalState>("internal_state");
    let running = internal.transcribe_running || internal.transcribe_starting;
    if request.values.current_device.id != current.values.current_device.id
        && !request.values.current_device.id.is_empty()
    {
        let devices = scrybe_core::audio::get_devices().map_err(|error| {
            SettingsError::new(SettingsErrorKind::InvalidDevice, error.to_string())
        })?;
        request.values.current_device = devices
            .into_iter()
            .find(|device| device.id == request.values.current_device.id)
            .ok_or_else(|| {
                SettingsError::new(
                    SettingsErrorKind::InvalidDevice,
                    "The selected audio source is no longer available.",
                )
            })?
            .into();
    }
    if request.model.is_some() && app.state::<SessionRuntime>().has_worker() && !running {
        return Err(SettingsError::new(
            SettingsErrorKind::ModelBusy,
            "The previous session is still stopping. Try again, or restart Scrybe if it continues.",
        ));
    }
    let manager = app.state::<SharedAsrEngine>();
    let has_loaded_engine = manager
        .try_lock()
        .map(|guard| guard.is_some())
        .unwrap_or(true);
    let model_store = app.state::<ModelStore>().inner().clone();
    let _progress_guard = ModelProgressGuard::new(app.clone(), ModelProgressOrigin::Apply);
    let prepared = prepare_change(
        request,
        &current,
        running,
        has_loaded_engine,
        |selection| resolve_selection(app, &model_store, selection),
        |resolved, config| prepare_model(app, &model_store, resolved, config),
    )?;

    let next_pack_language = prepared
        .model
        .as_ref()
        .and_then(|model| model.engine.pack().language.clone())
        .or_else(|| crate::translation::current_pack_language(app));
    if let Some(pair) = crate::translation::resolve_translation_pair(
        prepared.snapshot.model_source,
        next_pack_language.as_deref(),
        prepared.snapshot.values.translation.target_language,
    ) {
        tauri::async_runtime::block_on(crate::translation::ensure_translation_model(
            app,
            pair,
            ModelProgressOrigin::Apply,
        ))
        .map_err(|error| SettingsError::new(SettingsErrorKind::TranslationDownload, error))?;
    }

    let mut manager_guard = if prepared.model.is_some() {
        Some(try_settings_manager(&manager)?)
    } else {
        None
    };
    let _commit = runtime.commit.lock().unwrap();
    let previous = syncer.snapshot::<AppState>("app_state");
    let mut next = previous.clone();
    prepared.snapshot.values.write_to(&mut next);
    next.model_source = prepared.snapshot.model_source;
    next.model_path = prepared.snapshot.model_path.clone();
    let store = app
        .store(StateSyncerConfig::default().filename)
        .map_err(|error| SettingsError::new(SettingsErrorKind::Save, error))?;
    store.set("app_state", serde_json::json!(next));
    if let Err(error) = store.save() {
        store.set("app_state", serde_json::json!(previous));
        return Err(SettingsError::new(SettingsErrorKind::Save, error));
    }

    let mut retired_engine = None;
    let mut next_runtime = None;
    if let Some(model) = prepared.model {
        retired_engine = manager_guard.as_mut().unwrap().replace(model.engine);
        next_runtime = Some(model.runtime);
    }
    drop(manager_guard);
    let prunable = prepared.prunable;
    if let Some(retired) = retired_engine {
        let prune_store = model_store.clone();
        let _ = std::thread::Builder::new()
            .name("scrybe-model-cleanup".into())
            .spawn(move || {
                drop(retired);
                if let Some((lang, keep)) = prunable {
                    prune_store.prune_superseded_packs(lang, &keep);
                }
            });
    } else if let Some((lang, keep)) = prunable {
        model_store.prune_superseded_packs(lang, &keep);
    }
    let ws = app.state::<WebsocketManager>();
    syncer.update("app_state", next.clone(), true);
    if let Some(asr_runtime) = next_runtime {
        let internal_ref = syncer.get::<InternalState>("internal_state");
        {
            let mut internal = internal_ref.lock().unwrap();
            internal.asr_runtime = asr_runtime;
        }
        drop(internal_ref);
        let response = WebsocketManager::to_ws_response(
            "internal_state_update".to_owned(),
            syncer.snapshot::<InternalState>("internal_state"),
        );
        if let Ok(message) = serde_json::to_string(&response) {
            ws.inner().clone().broadcast(message);
        }
    }
    let response = WebsocketManager::to_ws_response("app_state_update".to_owned(), next);
    if let Ok(message) = serde_json::to_string(&response) {
        ws.inner().clone().broadcast(message);
    }
    crate::translation::clear_startup_translation_error(app);
    crate::translation::notify_config_changed(app);
    Ok(prepared.snapshot)
}

#[tauri::command]
pub async fn get_model_status(app: AppHandle) -> ModelStatusSnapshot {
    let model_store = app.state::<ModelStore>();
    let cached_languages = model_store
        .list_cached_packs()
        .into_iter()
        .map(|pack| CachedLanguageModel {
            language: pack.language,
            name: pack.name,
            version: pack.version,
        })
        .collect();
    let (active_progress, active_translation_progress) = {
        let runtime = app.state::<SettingsRuntime>();
        let model_progress = runtime.active_model_progress.lock().unwrap().clone();
        let translation_progress = runtime.active_translation_progress.lock().unwrap().clone();
        (model_progress, translation_progress)
    };
    let cached_translation_models = match app.translation().inventory().await {
        Ok(entries) => entries
            .into_iter()
            .filter(|entry| matches!(entry.state, InstallationStateDto::PresentUnverified))
            .filter_map(|entry| {
                let pair = entry.pair?;
                let (name, version) = entry
                    .installed
                    .map(|model| (model.id, model.version))
                    .unwrap_or_default();
                Some(CachedTranslationModel {
                    source: pair.source,
                    target: pair.target,
                    name,
                    version,
                })
            })
            .collect(),
        Err(_) => Vec::new(),
    };
    ModelStatusSnapshot {
        cached_languages,
        active_progress,
        cached_translation_models,
        active_translation_progress,
    }
}

#[tauri::command]
pub async fn apply_settings(
    app: AppHandle,
    request: SettingsRequest,
) -> Result<SettingsSnapshot, SettingsError> {
    tauri::async_runtime::spawn_blocking(move || apply(&app, request))
        .await
        .map_err(|error| SettingsError::new(SettingsErrorKind::Internal, error))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn occupied_model_rejects_settings_without_waiting_or_mutating() {
        let manager = Mutex::new(7);
        let guard = manager.lock().unwrap();
        let error = try_settings_manager(&manager).unwrap_err();
        assert!(matches!(error.kind, SettingsErrorKind::ModelBusy));
        assert_eq!(*guard, 7);
        drop(guard);
        assert_eq!(*try_settings_manager(&manager).unwrap(), 7);
    }

    fn current() -> SettingsSnapshot {
        SettingsSnapshot::from(&AppState {
            model_source: ModelSource::Managed {
                language: ModelLanguage::En,
            },
            model_path: "/models/nemotron-160ms".into(),
            ..AppState::default()
        })
    }

    fn request() -> SettingsRequest {
        SettingsRequest {
            values: current().values,
            model: None,
        }
    }

    fn resolved(source: ModelSource, path: &str) -> ResolvedModel {
        ResolvedModel {
            source,
            path: path.into(),
            id: String::new(),
            name: String::new(),
            version: String::new(),
            prunable: None,
        }
    }

    #[test]
    fn tuning_segmentation_can_apply_live_without_loading_a_model() {
        let mut request = request();
        request.values.segmentation.pause_ms = 700;
        request.values.segmentation.max_segment_s = 20;
        let result = prepare_change::<()>(
            request,
            &current(),
            true,
            true,
            |_| panic!("unexpected resolve"),
            |_, _| panic!("unexpected load"),
        )
        .unwrap();
        assert_eq!(result.snapshot.values.segmentation.pause_ms, 700);
        assert_eq!(result.snapshot.values.segmentation.max_segment_s, 20);
        assert_eq!(result.snapshot.model_path, current().model_path);
        assert_eq!(result.snapshot.model_source, current().model_source);
    }

    #[test]
    fn tuning_translation_can_apply_live_without_loading_a_model() {
        use crate::types::{TranslationLanguage, TranslationOverlayMode, TranslationTimingMode};

        let mut request = request();
        request.values.translation = TranslationConfig {
            target_language: Some(TranslationLanguage::Rus),
            overlay_mode: TranslationOverlayMode::TranslatedOnly,
            timing_mode: TranslationTimingMode::FinalizedOnly,
        };
        let result = prepare_change::<()>(
            request,
            &current(),
            true,
            true,
            |_| panic!("unexpected resolve"),
            |_, _| panic!("unexpected load"),
        )
        .unwrap();
        assert_eq!(
            result.snapshot.values.translation.target_language,
            Some(TranslationLanguage::Rus)
        );
        assert_eq!(
            result.snapshot.values.translation.overlay_mode,
            TranslationOverlayMode::TranslatedOnly
        );
        assert_eq!(
            result.snapshot.values.translation.timing_mode,
            TranslationTimingMode::FinalizedOnly
        );
    }

    #[test]
    fn source_and_model_changes_are_rejected_live_before_preparation() {
        for model in [false, true] {
            let mut request = request();
            if model {
                request.model = Some(ModelSelection::Managed {
                    language: ModelLanguage::Ru,
                });
            } else {
                request.values.current_device.id = "other".into();
            }
            let error = prepare_change::<()>(
                request,
                &current(),
                true,
                true,
                |_| panic!("unexpected resolve"),
                |_, _| panic!("unexpected load"),
            )
            .err()
            .unwrap();
            assert_eq!(error.kind, SettingsErrorKind::Running);
        }
    }

    #[test]
    fn failed_model_preparation_keeps_the_original_settings() {
        let original = current();
        let mut request = request();
        request.values.segmentation.pause_ms = 1_500;
        request.model = Some(ModelSelection::Custom {
            path: "/models/bad-pack".into(),
        });
        let error = prepare_change::<()>(
            request,
            &original,
            false,
            true,
            |_| Ok(resolved(ModelSource::Custom, "/models/bad-pack")),
            |_, _| {
                Err(SettingsError::new(
                    SettingsErrorKind::ModelLoad,
                    "invalid pack",
                ))
            },
        )
        .err()
        .unwrap();
        assert_eq!(error.kind, SettingsErrorKind::ModelLoad);
        assert_eq!(original.values.segmentation, SegmentationConfig::default());
        assert_eq!(original.model_path, "/models/nemotron-160ms");
    }

    #[test]
    fn a_resolved_current_model_does_not_reload_when_engine_is_loaded() {
        let mut request = request();
        request.model = Some(ModelSelection::Managed {
            language: ModelLanguage::En,
        });
        let result = prepare_change::<()>(
            request,
            &current(),
            false,
            true,
            |_| Ok(resolved(current().model_source, &current().model_path)),
            |_, _| panic!("unexpected load"),
        )
        .unwrap();
        assert!(result.model.is_none());
    }

    #[test]
    fn retrying_same_model_reloads_when_no_engine_is_loaded() {
        let mut request = request();
        request.model = Some(ModelSelection::Managed {
            language: ModelLanguage::En,
        });
        let result = prepare_change::<&str>(
            request,
            &current(),
            false,
            false,
            |_| Ok(resolved(current().model_source, &current().model_path)),
            |_, _| Ok("loaded"),
        )
        .unwrap();
        assert_eq!(result.model, Some("loaded"));
    }

    #[test]
    fn switching_between_managed_languages_and_custom_triggers_reload() {
        let mut request = request();
        request.model = Some(ModelSelection::Managed {
            language: ModelLanguage::Ru,
        });
        let mut loaded_path = String::new();
        let result = prepare_change::<&str>(
            request,
            &current(),
            false,
            true,
            |sel| match sel {
                ModelSelection::Managed { language } => Ok(resolved(
                    ModelSource::Managed { language },
                    "/models/t-one-ru",
                )),
                ModelSelection::Custom { path } => Ok(resolved(ModelSource::Custom, &path)),
            },
            |res, _| {
                loaded_path = res.path.clone();
                Ok("loaded")
            },
        )
        .unwrap();
        assert_eq!(loaded_path, "/models/t-one-ru");
        assert_eq!(result.model, Some("loaded"));
        assert_eq!(
            result.snapshot.model_source,
            ModelSource::Managed {
                language: ModelLanguage::Ru
            }
        );
        assert_eq!(result.snapshot.model_path, "/models/t-one-ru");
    }

    #[test]
    fn rejects_invalid_segmentation_values() {
        let invalid_configs = [
            SegmentationConfig {
                pause_ms: 399,
                ..SegmentationConfig::default()
            },
            SegmentationConfig {
                pause_ms: 3_001,
                ..SegmentationConfig::default()
            },
            SegmentationConfig {
                max_segment_s: 9,
                ..SegmentationConfig::default()
            },
            SegmentationConfig {
                max_segment_s: 91,
                ..SegmentationConfig::default()
            },
            SegmentationConfig {
                max_segment_words: 5,
                ..SegmentationConfig::default()
            },
            SegmentationConfig {
                max_segment_words: 81,
                ..SegmentationConfig::default()
            },
        ];
        for segmentation in invalid_configs {
            let mut request = request();
            request.values.segmentation = segmentation;
            let error = prepare_change::<()>(
                request,
                &current(),
                false,
                true,
                |_| panic!(),
                |_, _| panic!(),
            )
            .err()
            .unwrap();
            assert_eq!(error.kind, SettingsErrorKind::InvalidValue);
        }
    }

    #[test]
    fn merging_settings_preserves_other_page_preferences() {
        let mut state = AppState::default();
        state.sidebar_open = false;
        state.overlay_config.style.font_size = 65;
        let mut values = SettingsValues::from(&state);
        values.segmentation.pause_ms = 1_500;
        values.write_to(&mut state);
        assert!(!state.sidebar_open);
        assert_eq!(state.overlay_config.style.font_size, 65);
        assert_eq!(state.segmentation.pause_ms, 1_500);
    }

    #[test]
    fn legacy_whisper_and_segment_size_store_fields_are_ignored_cleanly() {
        let state: AppState = serde_json::from_value(serde_json::json!({
            "sidebar_open": false,
            "audio_segment_size": 23,
            "model_path": "/models/ggml-base-q8_0.bin",
            "whisper_params": {
                "language": "ru",
                "toggles": {"translate": [true], "print_special": true}
            },
            "advanced_settings": {
                "hallucination_protection_enabled": true,
                "vad_sensitivity": "strict"
            }
        }))
        .unwrap();
        assert!(!state.sidebar_open);
        assert_eq!(state.segmentation, SegmentationConfig::default());
        assert_eq!(
            state.model_source,
            ModelSource::Managed {
                language: ModelLanguage::En
            }
        );
        assert_eq!(state.model_path, "");
        assert_eq!(state.transcription_settings, StreamingConfig::default());
        let saved = serde_json::to_value(state).unwrap();
        assert!(saved.get("audio_segment_size").is_none());
        assert!(saved.get("whisper_params").is_none());
        assert!(saved.get("advanced_settings").is_none());
    }

    #[test]
    fn operation_gate_rejects_competing_start_or_apply_without_waiting() {
        let runtime = SettingsRuntime::default();
        let operation = runtime.operation.try_lock().unwrap();
        assert!(runtime.operation.try_lock().is_err());
        assert!(runtime.commit.try_lock().is_ok());
        drop(operation);
        assert!(runtime.operation.try_lock().is_ok());
    }
}
