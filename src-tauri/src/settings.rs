use std::sync::Mutex;

use scrybe_core::{
    asr::{ModelPackSpec, SherpaStreamingEngine, StreamingConfig},
    devices::AudioDevice,
};
use serde::{Deserialize, Serialize};
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_store::StoreExt;

use crate::{
    types::AppState, AsrRuntimeState, InternalState, SessionRuntime, SharedAsrEngine, StateSyncer,
    StateSyncerConfig, WebsocketManager,
};

#[derive(Default)]
pub struct SettingsRuntime {
    pub operation: Mutex<()>,
    pub commit: Mutex<()>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, specta::Type)]
pub struct SettingsValues {
    pub current_device: AudioDevice,
    pub audio_segment_size: u64,
    pub transcription_settings: StreamingConfig,
}

impl From<&AppState> for SettingsValues {
    fn from(state: &AppState) -> Self {
        Self {
            current_device: state.current_device.clone(),
            audio_segment_size: state.audio_segment_size,
            transcription_settings: state.transcription_settings.clone(),
        }
    }
}

impl SettingsValues {
    pub fn write_to(&self, state: &mut AppState) {
        state.current_device = self.current_device.clone();
        state.audio_segment_size = self.audio_segment_size;
        state.transcription_settings = self.transcription_settings.clone();
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
pub struct SettingsSnapshot {
    pub values: SettingsValues,
    pub model_path: String,
}

impl From<&AppState> for SettingsSnapshot {
    fn from(state: &AppState) -> Self {
        Self {
            values: SettingsValues::from(state),
            model_path: state.model_path.clone(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ModelSelection {
    Directory { path: String },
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

#[derive(Clone, Copy, Debug, Serialize, Deserialize, specta::Type)]
#[serde(rename_all = "snake_case")]
pub enum SettingsApplyPhase {
    Downloading,
    Loading,
    Applying,
}

struct PreparedChange<M> {
    snapshot: SettingsSnapshot,
    model: Option<M>,
}

fn prepare_change<M>(
    request: SettingsRequest,
    current: &SettingsSnapshot,
    running: bool,
    resolve: impl FnOnce(ModelSelection) -> Result<String, SettingsError>,
    load: impl FnOnce(&str, &StreamingConfig) -> Result<M, SettingsError>,
) -> Result<PreparedChange<M>, SettingsError> {
    if !(5..=60).contains(&request.values.audio_segment_size) {
        return Err(SettingsError::new(
            SettingsErrorKind::InvalidValue,
            "Segment length must be between 5 and 60 seconds.",
        ));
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
    let path = match request.model {
        Some(selection) => resolve(selection)?,
        None => current.model_path.clone(),
    };
    let needs_reload = !path.is_empty() && (path != current.model_path || streaming_changed);
    let model = if needs_reload {
        Some(load(&path, &request.values.transcription_settings)?)
    } else {
        None
    };
    Ok(PreparedChange {
        snapshot: SettingsSnapshot {
            values: request.values,
            model_path: path,
        },
        model,
    })
}

fn progress(app: &AppHandle, phase: SettingsApplyPhase) {
    let _ = app.emit("settings_apply_progress", phase);
}

struct PreparedModel {
    engine: SherpaStreamingEngine,
    runtime: AsrRuntimeState,
}

fn prepare_model(
    app: &AppHandle,
    path: &str,
    config: &StreamingConfig,
) -> Result<PreparedModel, SettingsError> {
    progress(app, SettingsApplyPhase::Loading);
    let pack = ModelPackSpec::detect(path)
        .map_err(|error| SettingsError::new(SettingsErrorKind::ModelLoad, error))?;
    let model_name = pack.name.clone();
    let provider = config.provider.clone();
    let engine = SherpaStreamingEngine::new(pack, config.clone())
        .map_err(|error| SettingsError::new(SettingsErrorKind::ModelLoad, error))?;
    Ok(PreparedModel {
        engine,
        runtime: AsrRuntimeState::ready(provider, model_name),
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
    let syncer = app.state::<StateSyncer>();
    let current = SettingsSnapshot::from(&syncer.snapshot::<AppState>("app_state"));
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
    let prepared = prepare_change(
        request,
        &current,
        running,
        |selection| match selection {
            ModelSelection::Directory { path } => {
                ModelPackSpec::detect(&path)
                    .map_err(|error| SettingsError::new(SettingsErrorKind::ModelLoad, error))?;
                Ok(path)
            }
        },
        |path, config| prepare_model(app, path, config),
    )?;

    let manager = app.state::<SharedAsrEngine>();
    let mut manager_guard = if prepared.model.is_some() {
        Some(try_settings_manager(&manager)?)
    } else {
        None
    };
    progress(app, SettingsApplyPhase::Applying);
    let _commit = runtime.commit.lock().unwrap();
    let previous = syncer.snapshot::<AppState>("app_state");
    let mut next = previous.clone();
    prepared.snapshot.values.write_to(&mut next);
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
    if let Some(retired) = retired_engine {
        let _ = std::thread::Builder::new()
            .name("scrybe-model-cleanup".into())
            .spawn(move || drop(retired));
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
    Ok(prepared.snapshot)
}

#[tauri::command]
#[specta::specta]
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

    #[test]
    fn tuning_segment_size_can_apply_live_without_loading_a_model() {
        let mut request = request();
        request.values.audio_segment_size = 22;
        let result = prepare_change::<()>(
            request,
            &current(),
            true,
            |_| panic!("unexpected resolve"),
            |_, _| panic!("unexpected load"),
        )
        .unwrap();
        assert_eq!(result.snapshot.values.audio_segment_size, 22);
        assert_eq!(result.snapshot.model_path, current().model_path);
    }

    #[test]
    fn source_and_model_changes_are_rejected_live_before_preparation() {
        for model in [false, true] {
            let mut request = request();
            if model {
                request.model = Some(ModelSelection::Directory {
                    path: "/models/ru-pack".into(),
                });
            } else {
                request.values.current_device.id = "other".into();
            }
            let error = prepare_change::<()>(
                request,
                &current(),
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
        request.values.audio_segment_size = 33;
        request.model = Some(ModelSelection::Directory {
            path: "/models/bad-pack".into(),
        });
        let error = prepare_change::<()>(
            request,
            &original,
            false,
            |_| Ok("/models/bad-pack".into()),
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
        assert_eq!(original.values.audio_segment_size, 30);
        assert_eq!(original.model_path, "/models/nemotron-160ms");
    }

    #[test]
    fn a_resolved_current_model_does_not_reload() {
        let mut request = request();
        request.model = Some(ModelSelection::Directory {
            path: current().model_path,
        });
        let result = prepare_change::<()>(
            request,
            &current(),
            false,
            |_| Ok(current().model_path),
            |_, _| panic!("unexpected load"),
        )
        .unwrap();
        assert!(result.model.is_none());
    }

    #[test]
    fn switching_to_another_language_pack_directory_triggers_reload() {
        let mut request = request();
        request.model = Some(ModelSelection::Directory {
            path: "/models/ru-zipformer".into(),
        });
        let mut loaded_path = String::new();
        let result = prepare_change::<&str>(
            request,
            &current(),
            false,
            |sel| match sel {
                ModelSelection::Directory { path } => Ok(path),
            },
            |path, _| {
                loaded_path = path.to_owned();
                Ok("loaded")
            },
        )
        .unwrap();
        assert_eq!(loaded_path, "/models/ru-zipformer");
        assert_eq!(result.model, Some("loaded"));
        assert_eq!(result.snapshot.model_path, "/models/ru-zipformer");
    }

    #[test]
    fn rejects_invalid_segment_lengths() {
        for size in [0, 4, 61, u64::MAX] {
            let mut request = request();
            request.values.audio_segment_size = size;
            let error =
                prepare_change::<()>(request, &current(), false, |_| panic!(), |_, _| panic!())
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
        values.audio_segment_size = 24;
        values.write_to(&mut state);
        assert!(!state.sidebar_open);
        assert_eq!(state.overlay_config.style.font_size, 65);
        assert_eq!(state.audio_segment_size, 24);
    }

    #[test]
    fn legacy_whisper_store_fields_are_ignored_cleanly() {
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
        assert_eq!(state.audio_segment_size, 23);
        assert_eq!(state.model_path, "/models/ggml-base-q8_0.bin");
        assert_eq!(state.transcription_settings, StreamingConfig::default());
        let saved = serde_json::to_value(state).unwrap();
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
