mod overlay;
use overlay::{start_overlay_test, stop_overlay_test, update_overlay_test, OverlayTestState};
use rust_embed::RustEmbed;
use scrybe_core::{
    asr::{
        ModelPackSpec, SherpaStreamingEngine, StreamingConfig, TranscriptItem, TranscriptSegment,
    },
    audio::{self, AudioError, AudioManager},
    devices::AudioDeviceOption,
    metrics::{rms_level, AudioMetricsState, InferenceTimingStats},
    segments::{
        GateTelemetryState, SegmentAccumulator, SegmentEmissionDecision, SegmentEmissionGate,
        StreamSegmenter,
    },
};
use serde::{Deserialize, Serialize};
#[cfg(any(debug_assertions, feature = "gen_bindings"))]
use specta_typescript::Typescript;
use std::{
    collections::HashMap,
    env,
    sync::{Arc, Mutex},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
#[cfg(target_os = "macos")]
use tauri::TitleBarStyle;
use tauri::{AppHandle, Emitter, Manager, State, WebviewUrl, WebviewWindowBuilder};
use tauri_plugin_store::StoreExt;
use tauri_specta::collect_commands;
use tauri_svelte_synced_store::commands as sync_commands;
use tauri_svelte_synced_store::{
    StateSyncer, StateSyncerConfig, StateUpdate, SyncError, UpdateOutcome, UpdatePayload,
};
use tracing::{debug, error, info, warn};
use uuid::Uuid;
use warp::Filter;
use ws::WebsocketManager;

mod internal;
mod models;
use models::{ModelPackProgress, ModelStore};
mod session;
use session::{
    RunControl, SessionError, SessionErrorKind, SessionRequest, SessionReset, SessionRuntime,
    StartupPhase, START_POLL, START_TIMEOUT,
};
mod settings;
use settings::{
    apply_settings, get_model_status, pack_progress_to_model_progress, publish_model_progress,
    ModelProgress, ModelProgressGuard, ModelProgressOrigin, ModelProgressStage, ModelSelection,
    SettingsRuntime, SettingsValues,
};
mod translation;
use translation::{
    current_pack_language, notify_config_changed, reset_subtitle_translations,
    resolve_source_language, SubtitleTranslationCoordinator, TranslationRuntimeState,
    TranslationRuntimeStatus,
};
mod types;
mod ws;

const DEFAULT_AUDIO_STEP_SIZE: u64 = 80; // ms

// Panel Slate (--scrybe-color-surface: #14161a)
const CHROME_BG_RGB: (u8, u8, u8) = (20, 22, 26);

#[cfg(any(target_os = "windows", test))]
const fn rgb_to_win32_colorref((r, g, b): (u8, u8, u8)) -> u32 {
    ((b as u32) << 16) | ((g as u32) << 8) | (r as u32)
}
type SharedAsrEngine = Arc<Mutex<Option<SherpaStreamingEngine>>>;

#[derive(Clone, Copy, Debug, Default, Deserialize, Serialize, PartialEq, Eq, specta::Type)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AsrRuntimeStatus {
    #[default]
    Unconfigured,
    Downloading,
    Loading,
    Ready,
    Unavailable,
}

#[derive(Clone, Debug, Default, Deserialize, Serialize, specta::Type)]
#[serde(default)]
pub(crate) struct AsrRuntimeState {
    pub status: AsrRuntimeStatus,
    pub provider: String,
    pub model_name: String,
    pub model_version: String,
    pub model_id: String,
    pub reason: String,
}

impl AsrRuntimeState {
    pub(crate) fn unconfigured() -> Self {
        Self {
            status: AsrRuntimeStatus::Unconfigured,
            provider: String::new(),
            model_name: String::new(),
            model_version: String::new(),
            model_id: String::new(),
            reason: String::new(),
        }
    }

    pub(crate) fn downloading() -> Self {
        Self {
            status: AsrRuntimeStatus::Downloading,
            provider: String::new(),
            model_name: String::new(),
            model_version: String::new(),
            model_id: String::new(),
            reason: String::new(),
        }
    }

    pub(crate) fn loading() -> Self {
        Self {
            status: AsrRuntimeStatus::Loading,
            provider: String::new(),
            model_name: String::new(),
            model_version: String::new(),
            model_id: String::new(),
            reason: String::new(),
        }
    }

    pub(crate) fn ready(
        provider: impl Into<String>,
        model_name: impl Into<String>,
        model_version: impl Into<String>,
        model_id: impl Into<String>,
    ) -> Self {
        Self {
            status: AsrRuntimeStatus::Ready,
            provider: provider.into(),
            model_name: model_name.into(),
            model_version: model_version.into(),
            model_id: model_id.into(),
            reason: String::new(),
        }
    }

    pub(crate) fn unavailable(reason: impl Into<String>) -> Self {
        Self {
            status: AsrRuntimeStatus::Unavailable,
            provider: String::new(),
            model_name: String::new(),
            model_version: String::new(),
            model_id: String::new(),
            reason: reason.into(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Serialize, specta::Type)]
#[serde(default)]
struct InternalState {
    transcribe_running: bool,
    transcribe_starting: bool,
    active_transcription_run_id: Option<String>,
    audio_step_size: u64,
    version: String,
    name: String,
    asr_runtime: AsrRuntimeState,
    translation_runtime: TranslationRuntimeState,
}

impl Default for InternalState {
    fn default() -> Self {
        Self {
            transcribe_running: false,
            transcribe_starting: false,
            active_transcription_run_id: None,
            audio_step_size: DEFAULT_AUDIO_STEP_SIZE,
            version: "".to_owned(),
            name: "".to_owned(),
            asr_runtime: AsrRuntimeState::default(),
            translation_runtime: TranslationRuntimeState::default(),
        }
    }
}

impl InternalState {
    fn claim_transcription_run(&mut self, run_id: String) -> bool {
        if self.transcribe_running || self.transcribe_starting {
            return false;
        }

        self.transcribe_starting = true;
        self.active_transcription_run_id = Some(run_id);
        true
    }

    fn mark_capture_ready(&mut self, run_id: &str) -> bool {
        if !self.is_transcription_run_active(run_id) {
            return false;
        }
        self.transcribe_starting = false;
        self.transcribe_running = true;
        true
    }

    fn stop_transcription(&mut self) {
        self.transcribe_running = false;
        self.transcribe_starting = false;
        self.active_transcription_run_id = None;
    }

    fn reset_runtime_only_state(&mut self) {
        self.stop_transcription();
    }

    fn is_transcription_run_active(&self, run_id: &str) -> bool {
        (self.transcribe_running || self.transcribe_starting)
            && self.active_transcription_run_id.as_deref() == Some(run_id)
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, specta::Type)]
struct AudioCaptureFailure {
    run_id: String,
    device_id: String,
    error: AudioError,
}

#[derive(RustEmbed)]
#[folder = "../build"]
struct Static;

#[cfg(any(debug_assertions, feature = "gen_bindings"))]
fn repo_root() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("src-tauri has no parent directory")
        .to_path_buf()
}

#[cfg(any(debug_assertions, feature = "gen_bindings"))]
fn typescript_exporter() -> Typescript {
    Typescript::default().header("/* eslint-disable */")
}

#[cfg(debug_assertions)]
fn binding_exports_enabled() -> bool {
    #[cfg(feature = "session-test-hooks")]
    if std::env::var_os("SCRYBE_TEST_SKIP_BINDING_EXPORT").as_deref()
        == Some(std::ffi::OsStr::new("1"))
    {
        return false;
    }
    true
}

#[cfg(any(debug_assertions, feature = "gen_bindings"))]
fn export_bindings(builder: &tauri_specta::Builder<tauri::Wry>, path: std::path::PathBuf) {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).expect("Failed to create bindings output directory");
    }

    builder
        .export(typescript_exporter(), path)
        .expect("Failed to export typescript bindings");
}

#[cfg(any(debug_assertions, feature = "gen_bindings"))]
fn export_app_bindings(handlers: &tauri_specta::Builder<tauri::Wry>) {
    export_bindings(handlers, repo_root().join("src/lib/bindings.ts"));

    #[cfg(all(debug_assertions, internal_enabled))]
    export_bindings(
        &internal::specta_builder(),
        repo_root().join("internal/frontend/bindings.ts"),
    );
}

#[cfg(feature = "gen_bindings")]
pub fn generate_bindings() {
    export_app_bindings(&specta_builder());
}

pub fn specta_builder() -> tauri_specta::Builder<tauri::Wry> {
    tauri_specta::Builder::<tauri::Wry>::new()
        .error_handling(tauri_specta::ErrorHandlingMode::Result)
        .dangerously_cast_bigints_to_number()
        .typ::<InternalState>()
        .typ::<OverlayTestState>()
        .typ::<AsrRuntimeState>()
        .typ::<AsrRuntimeStatus>()
        .typ::<TranslationRuntimeState>()
        .typ::<TranslationRuntimeStatus>()
        .typ::<types::AppState>()
        .typ::<types::HomeRightRailSettings>()
        .typ::<types::OverlayConfig>()
        .typ::<types::OverlayCanvas>()
        .typ::<types::OverlayLayout>()
        .typ::<types::OverlayAnchor>()
        .typ::<types::OverlayStyle>()
        .typ::<types::OverlayPadding>()
        .typ::<types::WebsocketRequest>()
        .typ::<types::WebsocketResponse>()
        .typ::<types::ModelLanguage>()
        .typ::<types::ModelSource>()
        .typ::<types::TranslationLanguage>()
        .typ::<types::TranslationOverlayMode>()
        .typ::<types::TranslationTimingMode>()
        .typ::<types::TranslationConfig>()
        .typ::<settings::ModelProgress>()
        .typ::<settings::ModelProgressStage>()
        .typ::<settings::ModelProgressOrigin>()
        .typ::<settings::CachedLanguageModel>()
        .typ::<settings::CachedTranslationModel>()
        .typ::<settings::TranslationModelProgress>()
        .typ::<settings::ModelStatusSnapshot>()
        .typ::<scrybe_core::asr::StreamingConfig>()
        .typ::<scrybe_core::asr::EndpointRules>()
        .typ::<scrybe_core::asr::TranscriptItem>()
        .typ::<scrybe_core::asr::SegmentTranslation>()
        .typ::<scrybe_core::asr::TranscriptSegment>()
        .typ::<AudioMetricsState>()
        .typ::<AudioCaptureFailure>()
        .typ::<scrybe_core::segments::GateTelemetryState>()
        .typ::<scrybe_core::segments::GateEvaluationTelemetryEntry>()
        .typ::<scrybe_core::segments::SegmentEmissionDecisionKind>()
        .typ::<scrybe_core::segments::SegmentSuppressionReason>()
        .typ::<scrybe_core::segments::SegmentationConfig>()
        .commands(collect_commands![
            start_transcribe,
            stop_transcribe,
            new_session,
            get_transcribe_running,
            get_audio_devices,
            get_model_status,
            apply_settings,
            emit_state,
            sync_commands::subscribe_state,
            sync_commands::unsubscribe_state,
            sync_commands::snapshot_state,
            update_state,
            start_overlay_test,
            update_overlay_test,
            stop_overlay_test,
            relaunch_after_update,
        ])
}

const FORCE_UPDATE_FLAG: &str = "--force-update";

fn has_force_update_flag<I, S>(args: I) -> bool
where
    I: IntoIterator<Item = S>,
    S: AsRef<std::ffi::OsStr>,
{
    args.into_iter()
        .skip(1)
        .any(|arg| arg.as_ref() == FORCE_UPDATE_FLAG)
}

fn strip_force_update_flag(args: &mut Vec<std::ffi::OsString>) {
    args.retain(|arg| arg != FORCE_UPDATE_FLAG);
}

#[tauri::command]
fn relaunch_after_update(app: tauri::AppHandle) {
    let mut env = app.env();
    strip_force_update_flag(&mut env.args_os);
    app.cleanup_before_exit();
    tauri::process::restart(&env);
}

#[tauri::command]
fn emit_state(
    name: String,
    state_syncer: tauri::State<'_, tauri_svelte_synced_store::StateSyncer>,
) -> bool {
    tracing::info!("emit_state: {:?}", name);

    match name.as_str() {
        "internal_state" => state_syncer.emit::<InternalState>("internal_state"),
        "app_state" => state_syncer.emit::<types::AppState>("app_state"),
        "gate_telemetry" => state_syncer.emit::<GateTelemetryState>("gate_telemetry"),
        "audio_metrics" => state_syncer.emit::<AudioMetricsState>("audio_metrics"),
        "overlay_test" => state_syncer.emit::<OverlayTestState>("overlay_test"),
        _ => return false,
    };

    return true;
}

#[tauri::command]
fn update_state(
    app: AppHandle,
    ws_manager: State<'_, WebsocketManager>,
    mut state: StateUpdate,
    state_syncer: State<'_, StateSyncer>,
) -> Result<UpdateOutcome, SyncError> {
    let settings = (state.name == "app_state").then(|| app.state::<SettingsRuntime>());
    let _commit = settings
        .as_ref()
        .map(|runtime| runtime.commit.lock().unwrap());
    let (outcome, response) = match state.name.as_str() {
        "internal_state" => {
            let outcome = state_syncer.update_from_frontend(state)?;
            let response = matches!(outcome, UpdateOutcome::Synced { .. }).then(|| {
                WebsocketManager::to_ws_response(
                    "internal_state_update".to_owned(),
                    state_syncer.snapshot::<InternalState>("internal_state"),
                )
            });
            (outcome, response)
        }
        "app_state" => {
            let snapshot = state_syncer.sync_snapshot("app_state", None, None)?;
            if state.base_revision != snapshot.revision {
                return state_syncer.update_from_frontend(state);
            }

            let UpdatePayload::Full { value } = state.payload else {
                return Err(SyncError::InvalidPatch(
                    "app_state updates must include a full snapshot".into(),
                ));
            };
            let mut next: types::AppState = serde_json::from_value(value.clone())
                .map_err(|error| SyncError::InvalidValue(error.to_string()))?;
            let current: types::AppState = serde_json::from_value(snapshot.value)
                .map_err(|error| SyncError::InvalidValue(error.to_string()))?;
            SettingsValues::from(&current).write_to(&mut next);
            next.model_source = current.model_source;
            next.model_path = current.model_path;

            let canonical = serde_json::to_value(&next)
                .map_err(|error| SyncError::SerializeFailed(error.to_string()))?;
            let normalized = canonical != value;
            state.payload = UpdatePayload::Full {
                value: canonical.clone(),
            };
            let outcome = state_syncer.update_from_frontend(state)?;
            let response = matches!(outcome, UpdateOutcome::Synced { .. })
                .then(|| WebsocketManager::to_ws_response("app_state_update".to_owned(), next));
            let outcome = match outcome {
                UpdateOutcome::Synced { revision, .. } | UpdateOutcome::Unchanged { revision }
                    if normalized =>
                {
                    UpdateOutcome::Synced {
                        revision,
                        canonical: Some(canonical),
                    }
                }
                outcome => outcome,
            };
            (outcome, response)
        }
        _ => return Err(SyncError::UnknownKey(state.name)),
    };
    if let Some(response) = response {
        match serde_json::to_string(&response) {
            Ok(message) => WebsocketManager::clone(&ws_manager).broadcast(message),
            Err(error) => error!("error creating websocket response: {error}"),
        }
    }
    Ok(outcome)
}

#[tauri::command]
async fn get_audio_devices() -> Result<Vec<AudioDeviceOption>, AudioError> {
    tauri::async_runtime::spawn_blocking(audio::get_devices)
        .await
        .map_err(|error| {
            AudioError::new(audio::AudioErrorKind::ServiceUnavailable, error.to_string())
        })?
}

#[tauri::command]
fn get_transcribe_running(
    state_syncer: tauri::State<'_, tauri_svelte_synced_store::StateSyncer>,
) -> bool {
    debug!(
        "{:?} get_transcribe_running",
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("Time went backwards")
            .as_millis()
    );
    let internal_state_ref = state_syncer.get::<InternalState>("internal_state");
    let state = internal_state_ref.lock().unwrap();
    state.transcribe_running
}

fn publish_stopped(syncer: &StateSyncer) {
    let state = syncer.get::<InternalState>("internal_state");
    state.lock().unwrap().stop_transcription();
}

#[tauri::command]
fn stop_transcribe(
    app: AppHandle,
    state_syncer: tauri::State<'_, StateSyncer>,
    request: Option<SessionRequest>,
) {
    app.state::<SessionRuntime>().stop(request.as_ref(), || {
        reset_subtitle_translations(&app);
        publish_stopped(&state_syncer);
    });
}

#[tauri::command]
fn new_session(
    app: AppHandle,
    state_syncer: tauri::State<'_, StateSyncer>,
    request: Option<SessionRequest>,
) -> SessionReset {
    app.state::<SessionRuntime>()
        .reset(request.as_ref(), |reset| {
            reset_subtitle_translations(&app);
            publish_stopped(&state_syncer);
            state_syncer.update("gate_telemetry", GateTelemetryState::default(), true);
            state_syncer.update("audio_metrics", AudioMetricsState::default(), true);
            let _ = app.emit("session_reset", reset);
            broadcast_session_event(
                &app,
                WebsocketManager::to_ws_response("session_reset".to_owned(), reset),
            );
        })
}

fn broadcast_session_event(app: &AppHandle, response: types::WebsocketResponse) {
    if let Ok(message) = serde_json::to_string(&response) {
        app.state::<WebsocketManager>()
            .inner()
            .clone()
            .broadcast(message);
    }
}

fn publish_segment(app: &AppHandle, segment: &TranscriptSegment) {
    let _ = app.emit("segment_update", segment);
    broadcast_session_event(
        app,
        WebsocketManager::to_ws_response("segment_update".to_owned(), segment),
    );
}

struct TranscriptionRunGuard {
    app: AppHandle,
    syncer: StateSyncer,
    run: RunControl,
}

impl Drop for TranscriptionRunGuard {
    fn drop(&mut self) {
        session_test_stall("cleanup");
        self.app
            .state::<SessionRuntime>()
            .worker_finished(&self.run, || publish_stopped(&self.syncer));
    }
}

#[cfg(feature = "session-test-hooks")]
fn session_test_stall(phase: &str) {
    if std::env::var("SCRYBE_SESSION_TEST_STALL").as_deref() != Ok(phase) {
        return;
    }
    info!(phase, "session test stall entered");
    loop {
        if std::env::var_os("SCRYBE_SESSION_TEST_RELEASE")
            .is_some_and(|path| std::path::Path::new(&path).exists())
        {
            return;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(not(feature = "session-test-hooks"))]
fn session_test_stall(_: &str) {}

#[tauri::command]
async fn start_transcribe(
    app: AppHandle,
    state_syncer: tauri::State<'_, StateSyncer>,
    request: Option<SessionRequest>,
) -> Result<(), SessionError> {
    let mut run = RunControl::new(Uuid::new_v4().to_string(), Instant::now() + START_TIMEOUT);
    run.request = request;
    let (tx, rx) = tokio::sync::oneshot::channel();
    let syncer = state_syncer.inner().clone();
    let device;
    {
        let settings = app.state::<SettingsRuntime>();
        let _operation = settings.operation.try_lock().map_err(|_| {
            SessionError::new(
                &run,
                StartupPhase::Preparing,
                SessionErrorKind::Busy,
                "Settings are being applied. Try again when they finish.",
            )
        })?;
        device = syncer
            .snapshot::<types::AppState>("app_state")
            .current_device;
        app.state::<SessionRuntime>().reserve(run.clone(), tx, || {
            let state = syncer.get::<InternalState>("internal_state");
            state
                .lock()
                .unwrap()
                .claim_transcription_run(run.id.clone());
        })?;
    }
    info!(run_id = %run.id, device_id = %device.id, "session startup requested");
    let supervisor_app = app.clone();
    let supervisor_syncer = syncer.clone();
    let supervisor_run = run.clone();
    match tauri::async_runtime::spawn(async move {
        supervise_start(
            supervisor_app,
            supervisor_syncer,
            supervisor_run,
            device,
            rx,
        )
        .await
    })
    .await
    {
        Ok(result) => result,
        Err(error) => {
            app.state::<SessionRuntime>().fail(
                &run,
                SessionErrorKind::Failed,
                error.to_string(),
                |_| publish_stopped(&syncer),
            );
            Err(SessionError::new(
                &run,
                StartupPhase::Preparing,
                SessionErrorKind::Failed,
                error.to_string(),
            ))
        }
    }
}

async fn supervise_start(
    app: AppHandle,
    syncer: StateSyncer,
    run: RunControl,
    device: scrybe_core::devices::AudioDevice,
    mut reply: tokio::sync::oneshot::Receiver<Result<(), SessionError>>,
) -> Result<(), SessionError> {
    let launcher = tauri::async_runtime::spawn(launch_transcription(
        app.clone(),
        syncer.clone(),
        run.clone(),
        device,
    ));
    let result = match tokio::time::timeout_at(run.deadline.into(), &mut reply).await {
        Ok(result) => result,
        Err(_) => {
            app.state::<SessionRuntime>()
                .timeout(&run, || publish_stopped(&syncer));
            reply.await
        }
    };
    launcher.abort();
    let result = result.unwrap_or_else(|_| {
        Err(SessionError::new(
            &run,
            StartupPhase::Preparing,
            SessionErrorKind::Failed,
            "The startup supervisor lost its response.",
        ))
    });
    match &result {
        Ok(()) => info!(run_id = %run.id, "session capture ready"),
        Err(error) => {
            info!(run_id = %run.id, phase = ?error.phase, kind = ?error.kind, details = %error.details, "session startup ended")
        }
    }
    result
}

async fn launch_transcription(
    app: AppHandle,
    syncer: StateSyncer,
    run: RunControl,
    device: scrybe_core::devices::AudioDevice,
) {
    let runtime = app.state::<SessionRuntime>();
    while runtime.has_worker() {
        if !runtime.phase(&run, StartupPhase::WaitingForPreviousRun) {
            return;
        }
        tokio::time::sleep(START_POLL).await;
    }
    loop {
        if !runtime.phase(&run, StartupPhase::WaitingForModel) {
            return;
        }
        let available = {
            let manager = app.state::<SharedAsrEngine>();
            let available = match manager.try_lock() {
                Ok(guard) => Some(guard.is_some()),
                Err(std::sync::TryLockError::WouldBlock) => None,
                Err(std::sync::TryLockError::Poisoned(_)) => Some(false),
            };
            available
        };
        match available {
            Some(true) => break,
            Some(false) => {
                runtime.fail(
                    &run,
                    SessionErrorKind::Unavailable,
                    "The transcription model is unavailable. Check Settings.",
                    |_| publish_stopped(&syncer),
                );
                return;
            }
            None => tokio::time::sleep(START_POLL).await,
        }
    }
    if !runtime.phase(&run, StartupPhase::OpeningDevice) || !runtime.claim_worker(&run) {
        return;
    }
    let worker_app = app.clone();
    let worker_syncer = syncer.clone();
    let worker_run = run.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("scrybe-session".into())
        .spawn(move || {
            transcribe(worker_app, worker_syncer, worker_run, device);
        })
    {
        runtime.fail(&run, SessionErrorKind::Failed, error.to_string(), |_| {
            publish_stopped(&syncer)
        });
        runtime.worker_finished(&run, || publish_stopped(&syncer));
    }
}

fn transcribe(
    app_handle_ref: AppHandle,
    state_syncer_ref: StateSyncer,
    run: RunControl,
    device: scrybe_core::devices::AudioDevice,
) {
    let _run = TranscriptionRunGuard {
        app: app_handle_ref.clone(),
        syncer: state_syncer_ref.clone(),
        run: run.clone(),
    };
    let engine_state_ref = app_handle_ref.state::<SharedAsrEngine>();
    let runtime = app_handle_ref.state::<SessionRuntime>();
    let writer: Arc<Mutex<Vec<f32>>> = Arc::new(Mutex::new(Vec::new()));
    let failure_app = app_handle_ref.clone();
    let failure_syncer = state_syncer_ref.clone();
    let failure_run = run.clone();
    let failure_device = device.id.clone();
    let on_error = Arc::new(move |error: AudioError| {
        failure_app.state::<SessionRuntime>().fail(
            &failure_run,
            SessionErrorKind::Failed,
            error.to_string(),
            |starting| {
                publish_stopped(&failure_syncer);
                if !starting {
                    let _ = failure_app.emit(
                        "audio_capture_failed",
                        AudioCaptureFailure {
                            run_id: failure_run.id.clone(),
                            device_id: failure_device.clone(),
                            error,
                        },
                    );
                }
            },
        );
    });
    let fail_start = |error: AudioError| {
        let kind = match error.kind {
            audio::AudioErrorKind::Timeout => SessionErrorKind::Timeout,
            audio::AudioErrorKind::Cancelled => SessionErrorKind::Cancelled,
            _ => SessionErrorKind::Failed,
        };
        runtime.fail(&run, kind, error.to_string(), |_| {
            publish_stopped(&state_syncer_ref)
        });
    };
    session_test_stall("opening_device");
    if run.cancelled() {
        return;
    }
    let mut audio_manager = match AudioManager::new_with_deadline(
        writer.clone(),
        device,
        run.cancelled.clone(),
        on_error,
        run.deadline,
    ) {
        Ok(manager) => manager,
        Err(error) => {
            fail_start(error);
            return;
        }
    };
    if !runtime.phase(&run, StartupPhase::StartingStream) {
        return;
    }
    session_test_stall("starting_stream");
    if let Err(error) = audio_manager.play_stream() {
        fail_start(error);
        return;
    }
    if !runtime.ready(&run, || {
        let state = state_syncer_ref.get::<InternalState>("internal_state");
        state.lock().unwrap().mark_capture_ready(&run.id);
        drop(state);
        state_syncer_ref.update("gate_telemetry", GateTelemetryState::default(), true);
        state_syncer_ref.update("audio_metrics", AudioMetricsState::default(), true);
    }) {
        return;
    }

    {
        let mut engine_guard = engine_state_ref.lock().unwrap();
        let Some(engine) = engine_guard.as_mut() else {
            drop(engine_guard);
            runtime.fail(
                &run,
                SessionErrorKind::Unavailable,
                "The transcription model is unavailable. Check Settings.",
                |_| publish_stopped(&state_syncer_ref),
            );
            return;
        };
        engine.reset_stream();
    }

    let mut segment_accumulator = SegmentAccumulator::new(Uuid::new_v4().to_string());
    let mut segment_emission_gate = SegmentEmissionGate::new();
    let mut stream_segmenter = StreamSegmenter::new(
        state_syncer_ref
            .snapshot::<types::AppState>("app_state")
            .segmentation,
        audio::ASR_SAMPLE_RATE,
    );
    let mut audio_metrics = AudioMetricsState::default();
    let mut inference_timing_stats = InferenceTimingStats::default();
    loop {
        let internal_state_ref = state_syncer_ref.snapshot::<InternalState>("internal_state");
        let app_state_ref = state_syncer_ref.snapshot::<types::AppState>("app_state");
        stream_segmenter.set_config(app_state_ref.segmentation);

        if run.cancelled() {
            info!("stopping transcription");
            break;
        }

        let step_ms = internal_state_ref.audio_step_size.clamp(20, 500);
        std::thread::sleep(Duration::from_millis(step_ms));

        if run.cancelled() {
            info!("stopping transcription");
            break;
        }

        let new_samples = if let Ok(mut guard) = writer.lock() {
            let input_rms = rms_level(&guard);
            audio_metrics.input_rms = input_rms;
            std::mem::take(&mut *guard)
        } else {
            audio_metrics.input_rms = 0.0;
            Vec::new()
        };
        audio_metrics.segment_sample_len = audio_metrics
            .segment_sample_len
            .saturating_add(new_samples.len() as u64);

        if !new_samples.is_empty() {
            let mut engine_guard = engine_state_ref.lock().unwrap();
            let Some(engine) = engine_guard.as_mut() else {
                error!("asr engine is unavailable");
                drop(engine_guard);
                runtime.fail(
                    &run,
                    SessionErrorKind::Unavailable,
                    "The transcription model is unavailable.",
                    |_| publish_stopped(&state_syncer_ref),
                );
                break;
            };

            session_test_stall("inference");
            if run.cancelled() {
                break;
            }
            let step_result =
                engine.accept_samples(&new_samples, audio::ASR_SAMPLE_RATE, Some(&run.cancelled));
            drop(engine_guard);
            if run.cancelled() {
                break;
            }
            let step = match step_result {
                Ok(Some(step)) => step,
                Ok(None) => break,
                Err(err) => {
                    error!("streaming inference error: {}", err);
                    runtime.publish(&run, || {
                        state_syncer_ref.update("audio_metrics", audio_metrics.clone(), true)
                    });
                    continue;
                }
            };

            if step.decode_steps > 0 {
                inference_timing_stats.record(step.inference_ms, &mut audio_metrics);
            }

            let seg_output = stream_segmenter.push_step(&step.text, new_samples.len());
            for update in seg_output.updates {
                let current_segment = segment_accumulator.replace_items(vec![TranscriptItem {
                    index: 0,
                    start_time: update.start_ms,
                    end_time: update.end_ms,
                    text: update.text,
                    detected_language: step.detected_language.clone(),
                }]);

                if run.cancelled() {
                    info!("stopping transcription");
                    break;
                }

                let evaluation = segment_emission_gate.evaluate(current_segment);
                let gate_emitted = matches!(evaluation.decision, SegmentEmissionDecision::Emit(_));
                audio_metrics.gate_total_evaluations += 1;
                if gate_emitted {
                    audio_metrics.gate_total_emits += 1;
                }
                audio_metrics.gate_emit_rate = audio_metrics.gate_total_emits as f64
                    / audio_metrics.gate_total_evaluations as f64;
                runtime.publish(&run, || {
                    let telemetry_ref =
                        state_syncer_ref.get::<GateTelemetryState>("gate_telemetry");
                    let mut telemetry = telemetry_ref.lock().unwrap();
                    telemetry.push(evaluation.telemetry);
                });

                match evaluation.decision {
                    SegmentEmissionDecision::Emit(mut segment) => {
                        let is_final = update.rollover_after.is_some();
                        segment.is_final = is_final;
                        let translation_cfg = app_state_ref.translation.clone();
                        let coordinator =
                            app_handle_ref.try_state::<SubtitleTranslationCoordinator>();
                        if let (Some(target), Some(coord)) =
                            (translation_cfg.target_language, coordinator.as_ref())
                        {
                            if translation_cfg.timing_mode
                                == types::TranslationTimingMode::LivePartials
                            {
                                segment.translation = coord.cached_translation(&segment.id, target);
                            }
                            if is_final
                                || translation_cfg.timing_mode
                                    == types::TranslationTimingMode::LivePartials
                            {
                                let pack_lang = current_pack_language(&app_handle_ref);
                                let source = resolve_source_language(
                                    app_state_ref.model_source,
                                    pack_lang.as_deref(),
                                );
                                coord.submit_segment(
                                    run.clone(),
                                    segment.clone(),
                                    source,
                                    target,
                                    translation_cfg.timing_mode,
                                    false,
                                );
                            }
                        }
                        runtime.publish(&run, || publish_segment(&app_handle_ref, &segment));
                    }
                    SegmentEmissionDecision::Suppress(reason) => {
                        debug!("suppressing segment update: {:?}", reason);
                    }
                }

                if let Some(reason) = update.rollover_after {
                    debug!(?reason, "rolling over logical segment");
                    let next_segment = segment_accumulator.rollover_now(Uuid::new_v4().to_string());
                    segment_emission_gate.reset_with_emitted(&next_segment);
                    audio_metrics.segment_sample_len = 0;
                }
            }

            if run.cancelled() {
                break;
            }

            if let Some(reason) = seg_output.rollover_without_emit {
                debug!(?reason, "rolling over segment on pause");
                let mut finalized = segment_accumulator.current().clone();
                if !finalized.items.is_empty() {
                    finalized.is_final = true;
                    let translation_cfg = app_state_ref.translation.clone();
                    if let (Some(target), Some(coord)) = (
                        translation_cfg.target_language,
                        app_handle_ref.try_state::<SubtitleTranslationCoordinator>(),
                    ) {
                        let pack_lang = current_pack_language(&app_handle_ref);
                        let source = resolve_source_language(
                            app_state_ref.model_source,
                            pack_lang.as_deref(),
                        );
                        coord.submit_segment(
                            run.clone(),
                            finalized,
                            source,
                            target,
                            translation_cfg.timing_mode,
                            true,
                        );
                    } else {
                        runtime.publish(&run, || publish_segment(&app_handle_ref, &finalized));
                    }
                }
                let next_segment = segment_accumulator.rollover_now(Uuid::new_v4().to_string());
                segment_emission_gate.reset_with_emitted(&next_segment);
                audio_metrics.segment_sample_len = 0;
            }

            if seg_output.reset_stream {
                if let Ok(mut engine_guard) = engine_state_ref.lock() {
                    if let Some(engine) = engine_guard.as_mut() {
                        engine.reset_stream();
                    }
                }
            }
        }

        runtime.publish(&run, || {
            state_syncer_ref.update("audio_metrics", audio_metrics.clone(), true)
        });
    }
}

fn publish_asr_runtime(app: &AppHandle, syncer: &StateSyncer, runtime: AsrRuntimeState) {
    let internal_ref = syncer.get::<InternalState>("internal_state");
    {
        let mut internal = internal_ref.lock().unwrap();
        internal.asr_runtime = runtime;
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

fn setup_local_asr_engine(
    app: &AppHandle,
    model_path: &str,
    streaming_config: &StreamingConfig,
    metadata: Option<(String, String, String)>,
) -> AsrRuntimeState {
    let manager_ref = app.state::<SharedAsrEngine>();
    if model_path.trim().is_empty() {
        *manager_ref.lock().unwrap() = None;
        info!("model_path is empty; waiting for user to select a sherpa-onnx model pack directory");
        return AsrRuntimeState::unconfigured();
    }

    let path = std::path::Path::new(model_path);
    if !path.is_dir() {
        *manager_ref.lock().unwrap() = None;
        info!(
            path = %model_path,
            "configured model_path is not a sherpa-onnx directory; marking unconfigured"
        );
        return AsrRuntimeState::unconfigured();
    }

    let pack = match ModelPackSpec::detect(path) {
        Ok(pack) => pack,
        Err(err) => {
            error!(
                target: inbound::capture::HANDLED_TARGET,
                "failed to detect sherpa-onnx model pack at {}: {}",
                model_path,
                err
            );
            *manager_ref.lock().unwrap() = None;
            return AsrRuntimeState::unavailable(err.to_string());
        }
    };

    let (model_id, model_name, model_version) =
        metadata.unwrap_or_else(|| (String::new(), pack.name.clone(), String::new()));
    let provider = streaming_config.provider.clone();
    match SherpaStreamingEngine::new(pack, streaming_config.clone()) {
        Ok(engine) => {
            *manager_ref.lock().unwrap() = Some(engine);
            AsrRuntimeState::ready(provider, model_name, model_version, model_id)
        }
        Err(err) => {
            error!(
                target: inbound::capture::HANDLED_TARGET,
                "failed to initialize sherpa-onnx engine for {}: {}",
                model_path,
                err
            );
            *manager_ref.lock().unwrap() = None;
            AsrRuntimeState::unavailable(err.to_string())
        }
    }
}

fn spawn_startup_model_sync(
    app: AppHandle,
    syncer: StateSyncer,
    store: ModelStore,
    language: types::ModelLanguage,
    has_cached_engine: bool,
) {
    let generation = app.state::<SettingsRuntime>().current_generation();
    tauri::async_runtime::spawn(async move {
        let progress_guard = (!has_cached_engine)
            .then(|| ModelProgressGuard::new(app.clone(), ModelProgressOrigin::Startup));
        let on_download_app = app.clone();
        let on_download_syncer = syncer.clone();
        let mut published_downloading = false;
        let installed = match store
            .ensure_latest_pack(language, move |pack_progress| {
                if !has_cached_engine {
                    let runtime = on_download_app.state::<SettingsRuntime>();
                    if runtime.current_generation() == generation {
                        if !published_downloading
                            && matches!(
                                pack_progress,
                                ModelPackProgress::Downloading { .. }
                                    | ModelPackProgress::Installing { .. }
                            )
                        {
                            published_downloading = true;
                            publish_asr_runtime(
                                &on_download_app,
                                &on_download_syncer,
                                AsrRuntimeState::downloading(),
                            );
                        }
                        publish_model_progress(
                            &on_download_app,
                            Some(pack_progress_to_model_progress(
                                ModelProgressOrigin::Startup,
                                language,
                                pack_progress,
                            )),
                        );
                    }
                }
            })
            .await
        {
            Ok(pack) => pack,
            Err(err) => {
                if has_cached_engine {
                    warn!(
                        language = %language.code(),
                        "startup model update check failed; continuing with cached pack: {err}"
                    );
                } else {
                    let runtime = app.state::<SettingsRuntime>();
                    if runtime.current_generation() == generation {
                        error!(
                            target: inbound::capture::HANDLED_TARGET,
                            "startup model download failed for {}: {}",
                            language.code(),
                            err
                        );
                        publish_asr_runtime(
                            &app,
                            &syncer,
                            AsrRuntimeState::unavailable(err.to_string()),
                        );
                    }
                }
                return;
            }
        };

        let commit_app = app.clone();
        let commit_syncer = syncer.clone();
        let commit_store = store.clone();
        let _ = tauri::async_runtime::spawn_blocking(move || {
            let _progress_guard = progress_guard;
            let runtime = commit_app.state::<SettingsRuntime>();
            if runtime.current_generation() != generation {
                return;
            }
            let installed_path = installed.path.to_string_lossy().into_owned();
            let current_app_state = commit_syncer.snapshot::<types::AppState>("app_state");
            if current_app_state.model_source != (types::ModelSource::Managed { language }) {
                return;
            }
            if has_cached_engine && current_app_state.model_path == installed_path {
                commit_store.prune_superseded_packs(language, &installed.dir_name);
                return;
            }
            let internal = commit_syncer.snapshot::<InternalState>("internal_state");
            if internal.transcribe_running || internal.transcribe_starting {
                info!(
                    pack_id = %installed.id,
                    version = %installed.version,
                    "downloaded newer transcription model while captions are active; deferring swap"
                );
                return;
            }
            let Ok(_operation) = runtime.operation.try_lock() else {
                return;
            };
            if runtime.current_generation() != generation {
                return;
            }
            let internal = commit_syncer.snapshot::<InternalState>("internal_state");
            if internal.transcribe_running || internal.transcribe_starting {
                return;
            }

            if !has_cached_engine {
                publish_asr_runtime(&commit_app, &commit_syncer, AsrRuntimeState::loading());
                publish_model_progress(
                    &commit_app,
                    Some(ModelProgress {
                        origin: ModelProgressOrigin::Startup,
                        target: ModelSelection::Managed { language },
                        stage: ModelProgressStage::Loading,
                        model_name: installed.name.clone(),
                        downloaded_bytes: 0,
                        total_bytes: 0,
                        completed_files: 0,
                        total_files: 0,
                    }),
                );
            }

            let streaming_config = commit_syncer
                .snapshot::<types::AppState>("app_state")
                .transcription_settings;
            let pack = match ModelPackSpec::detect(&installed.path) {
                Ok(pack) => pack,
                Err(err) => {
                    if !has_cached_engine {
                        publish_asr_runtime(
                            &commit_app,
                            &commit_syncer,
                            AsrRuntimeState::unavailable(err.to_string()),
                        );
                    }
                    return;
                }
            };
            let provider = streaming_config.provider.clone();
            let engine = match SherpaStreamingEngine::new(pack, streaming_config) {
                Ok(engine) => engine,
                Err(err) => {
                    if !has_cached_engine {
                        publish_asr_runtime(
                            &commit_app,
                            &commit_syncer,
                            AsrRuntimeState::unavailable(err.to_string()),
                        );
                    }
                    return;
                }
            };

            let manager = commit_app.state::<SharedAsrEngine>();
            let Ok(mut manager_guard) = manager.try_lock() else {
                return;
            };
            let _commit = runtime.commit.lock().unwrap();
            if runtime.current_generation() != generation {
                return;
            }
            let internal = commit_syncer.snapshot::<InternalState>("internal_state");
            if internal.transcribe_running || internal.transcribe_starting {
                return;
            }

            let mut next = commit_syncer.snapshot::<types::AppState>("app_state");
            next.model_source = types::ModelSource::Managed { language };
            next.model_path = installed_path;
            if let Ok(store_handle) = commit_app.store(StateSyncerConfig::default().filename) {
                store_handle.set("app_state", serde_json::json!(next));
                if let Err(err) = store_handle.save() {
                    warn!("failed to persist startup model path: {err}");
                }
            }

            let retired = manager_guard.replace(engine);
            drop(manager_guard);
            let keep_dir = installed.dir_name.clone();
            if let Some(retired) = retired {
                let prune_store = commit_store.clone();
                let _ = std::thread::Builder::new()
                    .name("scrybe-model-cleanup".into())
                    .spawn(move || {
                        drop(retired);
                        prune_store.prune_superseded_packs(language, &keep_dir);
                    });
            } else {
                commit_store.prune_superseded_packs(language, &keep_dir);
            }

            commit_syncer.update("app_state", next.clone(), true);
            if let Some(ws) = commit_app.try_state::<WebsocketManager>() {
                let response =
                    WebsocketManager::to_ws_response("app_state_update".to_owned(), next);
                if let Ok(message) = serde_json::to_string(&response) {
                    ws.inner().clone().broadcast(message);
                }
            }
            publish_asr_runtime(
                &commit_app,
                &commit_syncer,
                AsrRuntimeState::ready(provider, installed.name, installed.version, installed.id),
            );
            notify_config_changed(&commit_app);
        })
        .await;
    });
}

struct EmbedFile {
    data: std::borrow::Cow<'static, [u8]>,
}

impl warp::reply::Reply for EmbedFile {
    fn into_response(self) -> warp::reply::Response {
        let body = match self.data {
            std::borrow::Cow::Borrowed(bytes) => bytes.into(),
            std::borrow::Cow::Owned(bytes) => bytes.into(),
        };
        warp::reply::Response::new(body)
    }
}

fn inbound_build_info() -> inbound::BuildInfo {
    inbound::BuildInfo {
        app_version: env!("CARGO_PKG_VERSION").to_owned(),
        app_commit: option_env!("INBOUND_GIT_SHA")
            .unwrap_or("unknown")
            .to_owned(),
        build_time: option_env!("INBOUND_BUILD_TIME")
            .unwrap_or("unknown")
            .to_owned(),
    }
}

fn internal_build_info(build_info: &inbound::BuildInfo) -> internal::InternalBuildInfo {
    internal::InternalBuildInfo {
        app_version: build_info.app_version.clone(),
        app_commit: build_info.app_commit.clone(),
        build_time: build_info.build_time.clone(),
    }
}

struct ScrybeScrubber;

impl inbound::Scrubber<tauri::Wry> for ScrybeScrubber {
    fn scrub(&self, app: &AppHandle) -> Result<Option<serde_json::Value>, String> {
        let state_syncer = app.state::<StateSyncer>();
        let snapshot = state_syncer.snapshot::<types::AppState>("app_state");
        let mut value = serde_json::to_value(snapshot).map_err(|err| err.to_string())?;
        if let Some(object) = value.as_object_mut() {
            object.insert(
                "model_path".to_owned(),
                serde_json::Value::String("[redacted]".to_owned()),
            );
        }
        Ok(Some(value))
    }
}

fn cleanup_before_exit(app: &AppHandle) {
    reset_subtitle_translations(app);
    if let Some(runtime) = app.try_state::<SessionRuntime>() {
        runtime.close();
    }
    // Native destruction must not run on the window event thread.
    if let Some(manager) = app.try_state::<SharedAsrEngine>() {
        if let Ok(mut guard) = manager.try_lock() {
            if let Some(manager) = guard.take() {
                let _ = std::thread::Builder::new()
                    .name("scrybe-model-cleanup".into())
                    .spawn(move || drop(manager));
            }
        }
    }
}

pub fn run() {
    // SAFETY: main calls run before any other initialization or threads are started.
    let nvidia_wayland_workaround_applied =
        unsafe { synth_tauri_runtime::apply_nvidia_wayland_workaround() };

    color_eyre::install().expect("failed to install color_eyre");

    let inbound_build = inbound_build_info();
    let internal_build = internal_build_info(&inbound_build);

    let builder = tauri::Builder::default()
        .plugin(
            tauri_plugin_log::Builder::new()
                .max_file_size(9_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepAll)
                .level(log::LevelFilter::Debug)
                .targets([
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::Stdout),
                    tauri_plugin_log::Target::new(tauri_plugin_log::TargetKind::LogDir {
                        file_name: None,
                    }),
                    inbound::capture::log_target(),
                ])
                .build(),
        )
        .plugin(tauri_plugin_fs::init())
        .plugin(tauri_plugin_os::init())
        .plugin(tauri_plugin_shell::init())
        .plugin(tauri_plugin_process::init())
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_store::Builder::new().build())
        .plugin(tauri_svelte_synced_store::plugin(StateSyncerConfig {
            default_persist: true,
            persist_keys: HashMap::from([
                ("gate_telemetry".to_owned(), false),
                ("audio_metrics".to_owned(), false),
                ("overlay_test".to_owned(), false),
            ]),
            ..Default::default()
        }))
        .plugin(inbound::init(inbound::Config {
            app: inbound::AppId::Scrybe,
            build: inbound_build,
            scrubber: Some(Arc::new(ScrybeScrubber)),
        }))
        .plugin(synth_translate::plugin::init(
            synth_translate::plugin::PluginConfig::default(),
        ))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_window_state::Builder::new().build())
        .manage(Arc::new(Mutex::new(None::<SherpaStreamingEngine>)))
        .manage(SettingsRuntime::default())
        .manage(SessionRuntime::default())
        .plugin(tauri_plugin_single_instance::init(|app, argv, cwd| {
            info!("{}, {argv:?}, {cwd}", app.package_info().name);
            app.emit("single-instance", argv).unwrap();
        }));

    let builder = internal::apply_plugins(builder, internal_build);

    let handlers = specta_builder();

    #[cfg(debug_assertions)]
    if binding_exports_enabled() {
        export_app_bindings(&handlers);
    }

    let app = builder
        .invoke_handler(handlers.invoke_handler())
        .setup(move |app| {
            if nvidia_wayland_workaround_applied {
                info!("NVIDIA on Wayland detected; disabled EGL explicit sync");
            }

            #[cfg(desktop)]
            {
                let force_update = has_force_update_flag(std::env::args_os());
                let mut updater_builder = tauri_plugin_updater::Builder::new();
                if force_update {
                    info!(
                        "Force-update flag enabled; latest release will always be treated as an update"
                    );
                    updater_builder = updater_builder.default_version_comparator(|_, _| true);
                }
                app.handle().plugin(updater_builder.build()).unwrap();
            }

            // This is also required if you want to use events
            handlers.mount_events(app)?;
            internal::setup(app)?;

            let working_dir = env::current_dir().expect("unable to get working dir");
            info!("Current working dir {}", working_dir.display());

            info!("setting up state");
            let state_syncer = app.state::<StateSyncer>().inner().clone();
            state_syncer.set("gate_telemetry", GateTelemetryState::default());
            state_syncer.set("audio_metrics", AudioMetricsState::default());
            state_syncer.set("overlay_test", OverlayTestState::default());
            let _ = state_syncer.load::<types::AppState>("app_state");

            let mut internal_state = state_syncer.load::<InternalState>("internal_state");
            internal_state.version = app.package_info().version.to_string();
            internal_state.name = app.package_info().name.to_string();
            internal_state.reset_runtime_only_state();

            let models_root = app
                .path()
                .app_data_dir()
                .expect("unable to resolve app data dir")
                .join("models")
                .join("transcription");
            let model_store = ModelStore::new(models_root).expect("failed to initialize model store");
            model_store.cleanup_staging();
            app.manage(model_store.clone());

            let (asr_runtime, startup_sync) = {
                let app_state_snapshot = state_syncer.snapshot::<types::AppState>("app_state");
                info!("setting up sherpa-onnx streaming engine");
                match app_state_snapshot.model_source {
                    types::ModelSource::Custom => (
                        setup_local_asr_engine(
                            app.handle(),
                            &app_state_snapshot.model_path,
                            &app_state_snapshot.transcription_settings,
                            None,
                        ),
                        None,
                    ),
                    types::ModelSource::Managed { language } => {
                        if let Some(cached) = model_store.resolve_cached_pack(language) {
                            let cached_path = cached.path.to_string_lossy().into_owned();
                            let runtime = setup_local_asr_engine(
                                app.handle(),
                                &cached_path,
                                &app_state_snapshot.transcription_settings,
                                Some((cached.id.clone(), cached.name.clone(), cached.version.clone())),
                            );
                            let loaded = runtime.status == AsrRuntimeStatus::Ready;
                            if loaded && app_state_snapshot.model_path != cached_path {
                                let mut updated = app_state_snapshot.clone();
                                updated.model_path = cached_path;
                                state_syncer.update("app_state", updated, true);
                            }
                            model_store.prune_superseded_packs(language, &cached.dir_name);
                            (runtime, Some((language, loaded)))
                        } else {
                            (AsrRuntimeState::downloading(), Some((language, false)))
                        }
                    }
                }
            };

            internal_state.asr_runtime = asr_runtime;
            state_syncer.update("internal_state", internal_state.clone(), true);

            info!("setting up websocket manager");
            let ws_manager = WebsocketManager::new(state_syncer.clone()).unwrap();

            app.manage(ws_manager.clone());

            let translation_coordinator =
                SubtitleTranslationCoordinator::start(app.handle().clone());
            app.manage(translation_coordinator);
            translation::spawn_startup_translation_sync(app.handle().clone());

            if let Some((language, has_cached_engine)) = startup_sync {
                spawn_startup_model_sync(
                    app.handle().clone(),
                    state_syncer.clone(),
                    model_store,
                    language,
                    has_cached_engine,
                );
            }

            let ws_manager_ref = ws_manager.clone();

            let _server_handle = tauri::async_runtime::spawn(async move {
                let static_files = warp::path!("app" / ..)
                    .and(warp::get())
                    .and(warp::path::tail())
                    .and_then(move |tail: warp::path::Tail| {
                        let tail_str = tail.as_str();
                        debug!("GET {}", tail_str);

                        // Try paths in order: exact path, path with .html, path/index.html
                        let paths_to_try = if tail_str.is_empty() {
                            vec!["index.html".to_string()]
                        } else {
                            vec![
                                tail_str.to_string(),
                                format!("{}.html", tail_str),
                                format!("{}/index.html", tail_str),
                            ]
                        };

                        async move {
                            for path in paths_to_try {
                                if let Some(file) = Static::get(&path) {
                                    let mime = mime_guess::from_path(&path).first_or_octet_stream();
                                    return Ok(warp::reply::with_header(
                                        EmbedFile { data: file.data },
                                        "content-type",
                                        mime.as_ref(),
                                    ));
                                }
                            }
                            Err(warp::reject::not_found())
                        }
                    })
                    .boxed();

                let ws_route =
                    warp::path!("ws" / ..)
                        .and(warp::ws())
                        .map(move |ws: warp::ws::Ws| {
                            debug!("ws_handler");
                            let ws_manager_ref = ws_manager_ref.clone();
                            ws.on_upgrade(move |socket| {
                                ws_manager_ref.clone().client_connection(socket)
                            })
                        });

                let cors = warp::cors()
                    .allow_any_origin()
                    .allow_methods([warp::http::Method::GET, warp::http::Method::POST])
                    .allow_headers([warp::http::header::CONTENT_TYPE]);

                let routes = static_files.or(ws_route).with(cors);
                warp::serve(routes).run(([127, 0, 0, 1], 3030)).await;
            });

            info!("creating main window");
            let win_builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::default())
                .title(&format!(
                    "{} {}",
                    internal_state.name.clone(),
                    internal_state.version.clone()
                ))
                .inner_size(1300.0, 900.0)
                .min_inner_size(880.0, 560.0)
                .resizable(true)
                .visible(false)
                .background_color(tauri::webview::Color(
                    CHROME_BG_RGB.0,
                    CHROME_BG_RGB.1,
                    CHROME_BG_RGB.2,
                    255,
                ));

            #[cfg(target_os = "linux")]
            let win_builder = win_builder
                .theme(Some(tauri::Theme::Dark))
                .icon(tauri::include_image!("./icons/32x32.png"))
                .expect("failed to set Scrybe window icon");

            #[cfg(target_os = "macos")]
            let win_builder = win_builder.title_bar_style(TitleBarStyle::Transparent);

            let _window = win_builder.build().unwrap();

            #[cfg(target_os = "macos")]
            {
                use objc2_app_kit::{NSColor, NSWindow};
                unsafe {
                    let ns_window = &*(_window.ns_window().unwrap() as *mut NSWindow);
                    let bg_color = NSColor::colorWithRed_green_blue_alpha(
                        f64::from(CHROME_BG_RGB.0) / 255.0,
                        f64::from(CHROME_BG_RGB.1) / 255.0,
                        f64::from(CHROME_BG_RGB.2) / 255.0,
                        1.0,
                    );
                    ns_window.setBackgroundColor(bg_color.downcast_ref());
                }
            }

            #[cfg(target_os = "windows")]
            {
                use windows::Win32::Foundation::{COLORREF, HWND};
                use windows::Win32::Graphics::Dwm::{
                    DwmSetWindowAttribute, DWMWA_CAPTION_COLOR, DWMWA_USE_IMMERSIVE_DARK_MODE,
                };
                let hwnd = HWND(_window.hwnd().unwrap().0);
                unsafe {
                    let use_dark_mode: i32 = 1;
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_USE_IMMERSIVE_DARK_MODE,
                        &use_dark_mode as *const i32 as *const std::ffi::c_void,
                        std::mem::size_of::<i32>() as u32,
                    );
                    let caption_color = COLORREF(rgb_to_win32_colorref(CHROME_BG_RGB));
                    let _ = DwmSetWindowAttribute(
                        hwnd,
                        DWMWA_CAPTION_COLOR,
                        &caption_color as *const COLORREF as *const std::ffi::c_void,
                        std::mem::size_of::<COLORREF>() as u32,
                    );
                }
            }

            #[cfg(all(debug_assertions, not(feature = "session-test-hooks")))]
            _window.open_devtools();

            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("error while building tauri application");

    app.run(|app, event| {
        if matches!(event, tauri::RunEvent::Exit) {
            cleanup_before_exit(app);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(debug_assertions)]
    #[test]
    fn binding_export_gate_requires_test_hooks_and_exact_opt_out() {
        if let Ok(expected) = std::env::var("SCRYBE_TEST_EXPECT_BINDING_EXPORT") {
            assert_eq!(binding_exports_enabled(), expected == "1");
            return;
        }
        for (flag, expected) in [
            (None, true),
            (Some("0"), true),
            (Some("1"), !cfg!(feature = "session-test-hooks")),
        ] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .args([
                    "--exact",
                    "tests::binding_export_gate_requires_test_hooks_and_exact_opt_out",
                ])
                .env(
                    "SCRYBE_TEST_EXPECT_BINDING_EXPORT",
                    if expected { "1" } else { "0" },
                )
                .env_remove("SCRYBE_TEST_SKIP_BINDING_EXPORT");
            if let Some(value) = flag {
                child.env("SCRYBE_TEST_SKIP_BINDING_EXPORT", value);
            }
            let output = child.output().unwrap();
            let stdout = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && stdout.contains("test result: ok. 1 passed"),
                "Binding export flag {flag:?}: {stdout}"
            );
        }
    }

    #[test]
    fn starting_is_reserved_but_not_listening_until_capture_is_ready() {
        let mut state = InternalState::default();
        assert!(state.claim_transcription_run("one".into()));
        assert!(state.transcribe_starting);
        assert!(!state.transcribe_running);
        assert!(!state.mark_capture_ready("stale"));
        assert!(state.mark_capture_ready("one"));
        assert!(!state.transcribe_starting);
        assert!(state.transcribe_running);
    }

    #[test]
    fn stopped_startup_cannot_activate_a_newer_run() {
        let mut state = InternalState::default();
        assert!(state.claim_transcription_run("one".into()));
        state.stop_transcription();
        assert!(state.claim_transcription_run("two".into()));
        assert!(!state.mark_capture_ready("one"));
        assert!(state.transcribe_starting);
        assert!(state.mark_capture_ready("two"));
        state.reset_runtime_only_state();
        assert!(!state.transcribe_starting && !state.transcribe_running);
    }

    #[test]
    fn starting_a_new_run_after_stop_invalidates_the_old_run() {
        let mut state = InternalState::default();

        assert!(state.claim_transcription_run("old".to_owned()));
        assert!(state.is_transcription_run_active("old"));

        state.stop_transcription();
        assert!(!state.is_transcription_run_active("old"));

        assert!(state.claim_transcription_run("new".to_owned()));
        assert!(!state.is_transcription_run_active("old"));
        assert!(state.is_transcription_run_active("new"));
    }

    #[test]
    fn duplicate_run_claim_is_rejected_until_current_run_stops() {
        let mut state = InternalState::default();

        assert!(state.claim_transcription_run("first".to_owned()));
        assert!(!state.claim_transcription_run("second".to_owned()));
        assert!(state.is_transcription_run_active("first"));
        assert!(!state.is_transcription_run_active("second"));
    }

    #[test]
    fn force_update_flag_is_detected_and_stripped_from_relaunch_args() {
        assert!(!has_force_update_flag(["scrybe"]));
        assert!(!has_force_update_flag(["--force-update"]));
        assert!(has_force_update_flag(["scrybe", "--force-update"]));

        let mut args = vec![
            std::ffi::OsString::from("scrybe"),
            std::ffi::OsString::from("--force-update"),
            std::ffi::OsString::from("--other"),
        ];
        strip_force_update_flag(&mut args);
        assert_eq!(
            args,
            vec![
                std::ffi::OsString::from("scrybe"),
                std::ffi::OsString::from("--other"),
            ]
        );
    }

    #[test]
    fn chrome_bg_colorref_matches_panel_slate() {
        assert_eq!(rgb_to_win32_colorref(CHROME_BG_RGB), 0x001A1614);
    }
}
