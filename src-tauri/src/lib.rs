#![forbid(unsafe_code)]

mod audio;
pub mod config;
pub mod context;
pub mod doctor;
pub mod engine;
pub mod models;
mod paste;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalPosition, LogicalSize, Manager, RunEvent, State, WebviewWindow,
    Window, WindowEvent, Wry,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::config::{AppSettings, HistoryItem, Paths};

const ENGINE_EVENT: &str = "whisperflow://engine";
const LOCALE_EVENT: &str = "whisperflow://locale";
const STATE_EVENT: &str = "whisperflow://state";
const DOWNLOAD_EVENT: &str = "whisperflow://download-progress";
const ISLAND_WINDOW_LABEL: &str = "island";
const ISLAND_MODE_EVENT: &str = "whisperflow://island-mode";
const ISLAND_TOP_MARGIN: f64 = 6.0;
const ISLAND_BOTTOM_MARGIN: f64 = 6.0;
const EXPAND_BLUR_GRACE: Duration = Duration::from_millis(250);
const COLLAPSE_SHRINK_DELAY: Duration = Duration::from_millis(200);
const DRAG_SNAP_DEBOUNCE: Duration = Duration::from_millis(260);

struct EngineStartGate(tokio::sync::Mutex<()>);

pub struct AppState {
    paths: Paths,
    settings: Mutex<AppSettings>,
    history: Mutex<Vec<HistoryItem>>,
    snapshot: Mutex<StateSnapshot>,
    recorder: Mutex<Option<audio::AudioRecorder>>,
    engine: Mutex<engine::ManagedEngine>,
    hide_gen: AtomicU64,
    transcribe_gen: AtomicU64,
    pending_stop: AtomicBool,
    from_ui: AtomicBool,
    duration_capped: AtomicBool,
    started_at: Mutex<Option<Instant>>,
    download_cancel: Arc<AtomicBool>,
    active_context: Mutex<context::ForegroundContext>,
    island_ctrl: Mutex<IslandController>,
    island_gen: AtomicU64,
    drag_snap_gen: AtomicU64,
    island_placing: AtomicBool,
    dialog_open: AtomicBool,
    enrolling_speaker: AtomicBool,
}

impl AppState {
    fn load() -> Self {
        let paths = config::default_paths();
        let _ = config::ensure_dir(&paths.root);
        let settings_existed = paths.settings_file().is_file();
        let mut settings = AppSettings::load(&paths);
        let mut dirty = config::migrate_legacy_settings(&mut settings);
        let model_missing = settings.model_path.trim().is_empty()
            || !Path::new(settings.model_path.trim()).is_dir();
        if model_missing {
            let discovered = engine::discover_models();
            if let Some(model) = discovered.models.iter().find(|item| item.recommended) {
                settings.model_path = model.path.clone();
                dirty = true;
            }
            if Path::new(&discovered.repo_path).is_dir()
                && settings.repo_path != discovered.repo_path
            {
                settings.repo_path = discovered.repo_path;
                dirty = true;
            }
        }
        if dirty || !settings_existed {
            let _ = settings.save(&paths);
        }
        let history = config::load_history(&paths);
        Self {
            paths,
            history: Mutex::new(history),
            settings: Mutex::new(settings),
            snapshot: Mutex::new(StateSnapshot::idle()),
            recorder: Mutex::new(None),
            engine: Mutex::new(engine::ManagedEngine::default()),
            hide_gen: AtomicU64::new(0),
            transcribe_gen: AtomicU64::new(0),
            pending_stop: AtomicBool::new(false),
            from_ui: AtomicBool::new(false),
            duration_capped: AtomicBool::new(false),
            started_at: Mutex::new(None),
            download_cancel: Arc::new(AtomicBool::new(false)),
            active_context: Mutex::new(context::ForegroundContext::default()),
            island_ctrl: Mutex::new(IslandController::default()),
            island_gen: AtomicU64::new(0),
            drag_snap_gen: AtomicU64::new(0),
            island_placing: AtomicBool::new(false),
            dialog_open: AtomicBool::new(false),
            enrolling_speaker: AtomicBool::new(false),
        }
    }
}

#[derive(Debug, Clone)]
struct IslandController {
    mode: IslandMode,
    expanded_at: Option<Instant>,
}

impl Default for IslandController {
    fn default() -> Self {
        Self {
            mode: IslandMode::Idle,
            expanded_at: None,
        }
    }
}

impl IslandController {
    fn transition(&mut self, target: IslandMode, now: Instant) -> bool {
        let was_expanded = self.mode == IslandMode::Expanded;
        self.mode = target;
        self.expanded_at = if target == IslandMode::Expanded {
            Some(now)
        } else {
            None
        };
        was_expanded
    }

    fn should_collapse_on_blur(&self, dialog_open: bool, now: Instant) -> bool {
        self.mode == IslandMode::Expanded
            && !dialog_open
            && self
                .expanded_at
                .map(|started| now.saturating_duration_since(started) >= EXPAND_BLUR_GRACE)
                .unwrap_or(false)
    }
}

fn try_begin_recording(snap: &mut StateSnapshot, enrolling: &AtomicBool) -> bool {
    if enrolling.load(Ordering::SeqCst) {
        return false;
    }
    if snap.state == "recording" || snap.state == "transcribing" {
        return false;
    }
    *snap = StateSnapshot {
        state: "recording".into(),
        text: String::new(),
        error: None,
        elapsed_ms: 0,
        pasted: false,
    };
    true
}

fn try_begin_enrollment(snap: &StateSnapshot, enrolling: &AtomicBool) -> Result<(), bool> {
    if snap.state == "recording" || snap.state == "transcribing" {
        return Err(true);
    }
    if enrolling
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_err()
    {
        return Err(false);
    }
    Ok(())
}

fn can_repaste_in_phase(phase: &str) -> bool {
    phase != "recording" && phase != "transcribing"
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
enum IslandMode {
    Idle,
    Active,
    Toast,
    Expanded,
}

impl IslandMode {
    fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "idle" => Some(Self::Idle),
            "active" => Some(Self::Active),
            "toast" => Some(Self::Toast),
            "expanded" => Some(Self::Expanded),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct IslandLayoutPayload {
    mode: IslandMode,
    dock: String,
}

struct FlagGuard<'a> {
    flag: &'a AtomicBool,
}

impl Drop for FlagGuard<'_> {
    fn drop(&mut self) {
        self.flag.store(false, Ordering::SeqCst);
    }
}

fn island_window_size(mode: IslandMode) -> (f64, f64) {
    match mode {
        IslandMode::Idle => (180.0, 56.0),
        IslandMode::Active | IslandMode::Toast => (344.0, 76.0),
        IslandMode::Expanded => (404.0, 468.0),
    }
}

pub(crate) fn compute_island_origin(
    work_x: f64,
    work_y: f64,
    work_w: f64,
    work_h: f64,
    win_w: f64,
    win_h: f64,
    dock: &str,
) -> (f64, f64) {
    let x = work_x + (work_w - win_w) / 2.0;
    let x_max = (work_x + work_w - win_w).max(work_x);
    let x = x.clamp(work_x, x_max);
    let y_max = (work_y + work_h - win_h).max(work_y);
    let y = if dock == "bottom" {
        (work_y + work_h - win_h - ISLAND_BOTTOM_MARGIN).clamp(work_y, y_max)
    } else {
        (work_y + ISLAND_TOP_MARGIN).clamp(work_y, y_max)
    };
    (x, y)
}

pub(crate) fn choose_dock_from_position(
    win_y: f64,
    win_h: f64,
    work_y: f64,
    work_h: f64,
) -> &'static str {
    if win_y + win_h / 2.0 < work_y + work_h / 2.0 {
        "top"
    } else {
        "bottom"
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct StateSnapshot {
    state: String,
    text: String,
    error: Option<String>,
    elapsed_ms: u64,
    pasted: bool,
}

impl StateSnapshot {
    fn idle() -> Self {
        Self {
            state: "idle".into(),
            text: String::new(),
            error: None,
            elapsed_ms: 0,
            pasted: false,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
struct LevelPayload {
    level: f32,
    bars: Vec<f32>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

fn live_snapshot(state: &AppState) -> StateSnapshot {
    let mut snap = lock(&state.snapshot).clone();
    if snap.state == "recording" {
        if let Some(started) = *lock(&state.started_at) {
            snap.elapsed_ms = millis(started.elapsed());
        }
    }
    snap
}

fn millis(duration: Duration) -> u64 {
    u64::try_from(duration.as_millis()).unwrap_or(u64::MAX)
}

async fn current_engine_status(app: &AppHandle) -> engine::EngineStatus {
    let settings = lock(&app.state::<AppState>().settings).clone();
    let health_ok = engine::check_asr_health(&settings.asr_url()).await.ok;
    lock(&app.state::<AppState>().engine).status(&settings.asr_mode, health_ok)
}

async fn emit_engine_status(app: &AppHandle) {
    let status = current_engine_status(app).await;
    let _ = app.emit(ENGINE_EVENT, status);
}

fn should_surface_session_event(current: u64, session: u64) -> bool {
    current == session
}

fn session_is_current(app: &AppHandle, session: u64) -> bool {
    should_surface_session_event(
        app.state::<AppState>()
            .transcribe_gen
            .load(Ordering::SeqCst),
        session,
    )
}

async fn ensure_managed_engine_ready(
    app: &AppHandle,
    settings: &AppSettings,
    poll_every: Duration,
    timeout: Duration,
    session: Option<u64>,
) -> Result<bool, String> {
    let gate = app.state::<EngineStartGate>();
    let _gate = gate.0.lock().await;

    let url = settings.asr_url();
    if engine::check_asr_health(&url).await.ok {
        emit_engine_status(app).await;
        return Ok(true);
    }
    if settings.asr_mode != "managed" {
        return Err(engine::format_transcribe_connect_error(
            &settings.locale,
            &url,
        ));
    }
    if session.is_some_and(|id| !session_is_current(app, id)) {
        return Ok(false);
    }
    let running = {
        let state = app.state::<AppState>();
        let mut engine = lock(&state.engine);
        engine.status(&settings.asr_mode, false).managed_by_self
    };
    if !running {
        let handle = app.clone();
        let settings_clone = settings.clone();
        let started = tauri::async_runtime::spawn_blocking(move || {
            let state = handle.state::<AppState>();
            let mut engine = lock(&state.engine);
            engine.start(&settings_clone)
        })
        .await
        .map_err(|e| format!("engine start join: {e}"))?;
        if let Err(error) = started {
            return Err(engine::format_engine_start_error(&error, &settings.locale));
        }
        emit_engine_status(app).await;
    }
    let deadline = Instant::now() + timeout;
    loop {
        if session.is_some_and(|id| !session_is_current(app, id)) {
            return Ok(false);
        }
        if engine::check_asr_health(&url).await.ok {
            emit_engine_status(app).await;
            return Ok(true);
        }
        if Instant::now() >= deadline {
            return Err(engine::format_engine_wake_timeout(&settings.locale));
        }
        tokio::time::sleep(poll_every).await;
    }
}

async fn auto_start_managed_engine(app: AppHandle) {
    let settings = lock(&app.state::<AppState>().settings).clone();
    let health = engine::check_asr_health(&settings.asr_url()).await;
    if health.ok {
        emit_engine_status(&app).await;
        return;
    }
    if !engine::should_start_managed_engine(&settings, false) {
        return;
    }
    if let Err(error) = ensure_managed_engine_ready(
        &app,
        &settings,
        Duration::from_millis(500),
        Duration::from_secs(20),
        None,
    )
    .await
    {
        eprintln!("whisper-flow auto-start engine: {error}");
    }
}

fn emit_state(
    app: &AppHandle,
    state: &str,
    text: &str,
    error: Option<String>,
    elapsed_ms: u64,
    pasted: bool,
) {
    let snap = StateSnapshot {
        state: state.to_string(),
        text: text.to_string(),
        error,
        elapsed_ms,
        pasted,
    };
    *lock(&app.state::<AppState>().snapshot) = snap.clone();
    let _ = app.emit(STATE_EVENT, snap);
}

fn island_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(ISLAND_WINDOW_LABEL)
}

fn island_monitor(window: &WebviewWindow) -> Option<tauri::Monitor> {
    window
        .current_monitor()
        .ok()
        .flatten()
        .or_else(|| window.primary_monitor().ok().flatten())
}

fn logical_work_area(monitor: &tauri::Monitor) -> (f64, f64, f64, f64) {
    let scale = {
        let value = monitor.scale_factor();
        if value > 0.0 {
            value
        } else {
            1.0
        }
    };
    let area = monitor.work_area();
    (
        f64::from(area.position.x) / scale,
        f64::from(area.position.y) / scale,
        f64::from(area.size.width) / scale,
        f64::from(area.size.height) / scale,
    )
}

fn place_island_window(app: &AppHandle, window: &WebviewWindow, mode: IslandMode, dock: &str) {
    let state = app.state::<AppState>();
    state.drag_snap_gen.fetch_add(1, Ordering::SeqCst);
    state.island_placing.store(true, Ordering::SeqCst);
    let _guard = FlagGuard {
        flag: &state.island_placing,
    };
    let (win_w, win_h) = island_window_size(mode);
    let _ = window.set_size(LogicalSize::new(win_w, win_h));
    if let Some(monitor) = island_monitor(window) {
        let (work_x, work_y, work_w, work_h) = logical_work_area(&monitor);
        let (x, y) = compute_island_origin(work_x, work_y, work_w, work_h, win_w, win_h, dock);
        let _ = window.set_position(LogicalPosition::new(x, y));
    }
}

fn emit_island_layout(app: &AppHandle, payload: &IslandLayoutPayload) {
    let _ = app.emit(ISLAND_MODE_EVENT, payload.clone());
}

fn apply_island_mode(app: &AppHandle, target: IslandMode, immediate_shrink: bool) -> IslandLayoutPayload {
    let state = app.state::<AppState>();
    let dock = config::normalize_island_dock(&lock(&state.settings).island_dock);
    let payload = IslandLayoutPayload {
        mode: target,
        dock: dock.clone(),
    };

    let (gen, was_expanded) = {
        let mut ctrl = lock(&state.island_ctrl);
        let gen = state.island_gen.fetch_add(1, Ordering::SeqCst) + 1;
        let was_expanded = ctrl.transition(target, Instant::now());
        (gen, was_expanded)
    };

    let deferred_collapse = target != IslandMode::Expanded && was_expanded && !immediate_shrink;
    let app_ui = app.clone();
    let dock_ui = dock.clone();
    let _ = app.run_on_main_thread(move || {
        let state = app_ui.state::<AppState>();
        if state.island_gen.load(Ordering::SeqCst) != gen {
            return;
        }
        let Some(window) = island_window(&app_ui) else {
            return;
        };
        if target == IslandMode::Expanded {
            place_island_window(&app_ui, &window, target, &dock_ui);
            let _ = window.set_focusable(true);
            let _ = window.show();
            let _ = window.set_focus();
        } else {
            let _ = window.set_focusable(false);
            if !deferred_collapse {
                if was_expanded && window.is_focused().unwrap_or(false) {
                    let _ = window.hide();
                }
                place_island_window(&app_ui, &window, target, &dock_ui);
                let _ = window.show();
            }
        }
    });

    emit_island_layout(app, &payload);

    if deferred_collapse {
        let app = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(COLLAPSE_SHRINK_DELAY).await;
            let app_ui = app.clone();
            let _ = app.run_on_main_thread(move || {
                let state = app_ui.state::<AppState>();
                if state.island_gen.load(Ordering::SeqCst) != gen {
                    return;
                }
                let mode = lock(&state.island_ctrl).mode;
                let dock = config::normalize_island_dock(&lock(&state.settings).island_dock);
                if let Some(window) = island_window(&app_ui) {
                    if window.is_focused().unwrap_or(false) {
                        let _ = window.hide();
                    }
                    place_island_window(&app_ui, &window, mode, &dock);
                    let _ = window.show();
                }
            });
        });
    }

    payload
}

fn schedule_return_to_idle(app: &AppHandle, delay_ms: u64) {
    let app = app.clone();
    let gen = app
        .state::<AppState>()
        .hide_gen
        .fetch_add(1, Ordering::SeqCst)
        + 1;
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_millis(delay_ms)).await;
        let state = app.state::<AppState>();
        if state.hide_gen.load(Ordering::SeqCst) != gen {
            return;
        }
        let phase = lock(&state.snapshot).state.clone();
        if phase == "recording" || phase == "transcribing" {
            return;
        }
        emit_state(&app, "idle", "", None, 0, false);
        collapse_island_if_needed(&app, IslandMode::Idle, true);
    });
}

fn collapse_island_if_needed(app: &AppHandle, target: IslandMode, immediate: bool) {
    if lock(&app.state::<AppState>().island_ctrl).mode != IslandMode::Expanded {
        apply_island_mode(app, target, immediate);
    }
}

fn toggle_island_expanded(app: &AppHandle) {
    let state = app.state::<AppState>();
    let phase = lock(&state.snapshot).state.clone();
    if !can_repaste_in_phase(&phase) {
        return;
    }
    let next = if lock(&state.island_ctrl).mode == IslandMode::Expanded {
        IslandMode::Idle
    } else {
        IslandMode::Expanded
    };
    apply_island_mode(app, next, true);
}

fn start_elapsed_ticker(app: &AppHandle, session: u64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let mut interval = tokio::time::interval(Duration::from_millis(250));
        interval.tick().await;
        loop {
            interval.tick().await;
            if !session_is_current(&app, session) {
                return;
            }
            let snap = live_snapshot(&app.state::<AppState>());
            if snap.state != "recording" {
                return;
            }
            let _ = app.emit(STATE_EVENT, snap);
        }
    });
}

fn start_max_duration_watch(app: &AppHandle, session: u64) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(Duration::from_secs(audio::MAX_RECORD_SECS)).await;
        if !session_is_current(&app, session) {
            return;
        }
        if lock(&app.state::<AppState>().snapshot).state != "recording" {
            return;
        }
        app.state::<AppState>()
            .duration_capped
            .store(true, Ordering::SeqCst);
        stop_and_transcribe(&app);
    });
}

fn start_recording(app: &AppHandle, from_ui: bool) {
    let state = app.state::<AppState>();
    {
        let mut snap = lock(&state.snapshot);
        if !try_begin_recording(&mut snap, &state.enrolling_speaker) {
            return;
        }
    }
    state.pending_stop.store(false, Ordering::SeqCst);
    state.from_ui.store(from_ui, Ordering::SeqCst);
    state.duration_capped.store(false, Ordering::SeqCst);
    state.hide_gen.fetch_add(1, Ordering::SeqCst);
    *lock(&state.started_at) = Some(Instant::now());
    let session = state.transcribe_gen.fetch_add(1, Ordering::SeqCst) + 1;
    let was_expanded = lock(&state.island_ctrl).mode == IslandMode::Expanded;
    if !was_expanded {
        *lock(&state.active_context) = context::detect_foreground_context();
        apply_island_mode(app, IslandMode::Active, true);
    } else {
        apply_island_mode(app, IslandMode::Active, true);
        let app_ctx = app.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(160)).await;
            if !session_is_current(&app_ctx, session) {
                return;
            }
            let ctx = tauri::async_runtime::spawn_blocking(context::detect_foreground_context)
                .await
                .unwrap_or_default();
            if session_is_current(&app_ctx, session) {
                *lock(&app_ctx.state::<AppState>().active_context) = ctx;
            }
        });
    }
    let _ = app.emit(STATE_EVENT, lock(&state.snapshot).clone());
    start_elapsed_ticker(app, session);
    start_max_duration_watch(app, session);

    let app_thread = app.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("whisper-flow-start-mic".into())
        .spawn(move || open_microphone(app_thread, session))
    {
        let locale = lock(&app.state::<AppState>().settings).locale.clone();
        emit_state(
            app,
            "error",
            "",
            Some(audio::format_audio_user_error(
                &format!("audio thread: {error}"),
                &locale,
            )),
            0,
            false,
        );
        collapse_island_if_needed(app, IslandMode::Toast, true);
        schedule_return_to_idle(app, 2600);
    }
}

fn open_microphone(app: AppHandle, session: u64) {
    let app_cb = app.clone();
    let app_err = app.clone();
    match audio::AudioRecorder::start(
        move |level, bars| {
            let _ = app_cb.emit("whisperflow://level", LevelPayload { level, bars });
        },
        move |error| {
            if !session_is_current(&app_err, session) {
                return;
            }
            if lock(&app_err.state::<AppState>().snapshot).state != "recording" {
                return;
            }
            app_err
                .state::<AppState>()
                .transcribe_gen
                .fetch_add(1, Ordering::SeqCst);
            let _ = lock(&app_err.state::<AppState>().recorder).take();
            let locale = lock(&app_err.state::<AppState>().settings).locale.clone();
            let message = audio::format_audio_user_error(&error, &locale);
            collapse_island_if_needed(&app_err, IslandMode::Toast, true);
            emit_state(&app_err, "error", "", Some(message), 0, false);
            schedule_return_to_idle(&app_err, 2600);
        },
    ) {
        Ok(recorder) => {
            let state = app.state::<AppState>();
            if !should_surface_session_event(
                state.transcribe_gen.load(Ordering::SeqCst),
                session,
            ) {
                drop(recorder);
                return;
            }
            if state.pending_stop.swap(false, Ordering::SeqCst) {
                finish_recorder(&app, recorder, session);
                return;
            }
            *lock(&state.recorder) = Some(recorder);
            if state.pending_stop.swap(false, Ordering::SeqCst) {
                if let Some(recorder) = lock(&state.recorder).take() {
                    finish_recorder(&app, recorder, session);
                }
            }
        }
        Err(error) => {
            if !session_is_current(&app, session) {
                return;
            }
            let locale = lock(&app.state::<AppState>().settings).locale.clone();
            collapse_island_if_needed(&app, IslandMode::Toast, true);
            emit_state(
                &app,
                "error",
                "",
                Some(audio::format_audio_user_error(&error, &locale)),
                0,
                false,
            );
            schedule_return_to_idle(&app, 2600);
        }
    }
}

fn stop_and_transcribe(app: &AppHandle) {
    let state = app.state::<AppState>();
    if lock(&state.snapshot).state != "recording" {
        return;
    }
    let session = state.transcribe_gen.load(Ordering::SeqCst);
    let recorder = lock(&state.recorder).take();
    if let Some(recorder) = recorder {
        finish_recorder(app, recorder, session);
    } else {
        state.pending_stop.store(true, Ordering::SeqCst);
    }
}

fn finish_recorder(app: &AppHandle, recorder: audio::AudioRecorder, session: u64) {
    let elapsed = lock(&app.state::<AppState>().started_at)
        .map(|t0| millis(t0.elapsed()))
        .unwrap_or(0);
    let locale = lock(&app.state::<AppState>().settings).locale.clone();
    let capped = app
        .state::<AppState>()
        .duration_capped
        .swap(false, Ordering::SeqCst);
    let transcribe_text = if capped {
        audio::format_max_duration_notice(&locale)
    } else {
        String::new()
    };
    emit_state(app, "transcribing", &transcribe_text, None, elapsed, false);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let encoded = tauri::async_runtime::spawn_blocking(move || recorder.stop_and_encode_wav())
            .await;
        match encoded {
            Ok(Ok((wav, duration_ms))) => {
                complete_transcription(app, wav, duration_ms.max(elapsed), session).await;
            }
            Ok(Err(error)) => {
                let locale = lock(&app.state::<AppState>().settings).locale.clone();
                emit_state(
                    &app,
                    "error",
                    "",
                    Some(error.to_user_message(&locale)),
                    elapsed,
                    false,
                );
                collapse_island_if_needed(&app, IslandMode::Toast, true);
                schedule_return_to_idle(&app, 2600);
            }
            Err(error) => {
                let locale = lock(&app.state::<AppState>().settings).locale.clone();
                emit_state(
                    &app,
                    "error",
                    "",
                    Some(audio::format_audio_user_error(
                        &format!("encode join: {error}"),
                        &locale,
                    )),
                    elapsed,
                    false,
                );
                collapse_island_if_needed(&app, IslandMode::Toast, true);
                schedule_return_to_idle(&app, 2600);
            }
        }
    });
}

fn toggle_recording(app: &AppHandle, from_ui: bool) {
    let phase = lock(&app.state::<AppState>().snapshot).state.clone();
    if phase == "recording" {
        stop_and_transcribe(app);
    } else if phase != "transcribing" {
        start_recording(app, from_ui);
    }
}

fn cancel_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    state.transcribe_gen.fetch_add(1, Ordering::SeqCst);
    state.pending_stop.store(true, Ordering::SeqCst);
    let _ = lock(&state.recorder).take();
    *lock(&state.started_at) = None;
    state.hide_gen.fetch_add(1, Ordering::SeqCst);
    emit_state(app, "idle", "", None, 0, false);
    collapse_island_if_needed(app, IslandMode::Idle, true);
}

async fn complete_transcription(app: AppHandle, wav: Vec<u8>, duration_ms: u64, session: u64) {
    if !session_is_current(&app, session) {
        return;
    }
    let settings = lock(&app.state::<AppState>().settings).clone();
    if settings.asr_mode == "managed" {
        let healthy = engine::check_asr_health(&settings.asr_url()).await.ok;
        if !healthy {
            if !session_is_current(&app, session) {
                return;
            }
            emit_state(
                &app,
                "transcribing",
                engine::waking_engine_message(&settings.locale),
                None,
                duration_ms,
                false,
            );
            match ensure_managed_engine_ready(
                &app,
                &settings,
                Duration::from_millis(400),
                Duration::from_secs(18),
                Some(session),
            )
            .await
            {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    emit_state(&app, "error", "", Some(error), duration_ms, false);
                    collapse_island_if_needed(&app, IslandMode::Toast, true);
                    schedule_return_to_idle(&app, 2600);
                    return;
                }
            }
            if !session_is_current(&app, session) {
                return;
            }
        }
    }
    let fg = lock(&app.state::<AppState>().active_context).clone();
    let wav_for_cache = if settings.retain_feedback_audio {
        Some(wav.clone())
    } else {
        None
    };
    match engine::transcribe_wav(wav, &settings, &fg).await {
        Ok(result) => {
            if !session_is_current(&app, session) {
                return;
            }
            let mut pasted = false;
            let mut paste_notice = None;
            if settings.auto_paste && !result.text.is_empty() {
                let from_ui = app.state::<AppState>().from_ui.load(Ordering::SeqCst);
                let restore = settings.restore_clipboard;
                let restore_ms = settings.clipboard_restore_ms.clamp(50, 2_000);
                let text = result.text.clone();
                match tauri::async_runtime::spawn_blocking(move || {
                    paste::paste_text_at_cursor(
                        &text,
                        paste::PasteOptions {
                            restore_clipboard: restore,
                            restore_delay: Duration::from_millis(restore_ms),
                            simulate_keys: !from_ui,
                        },
                    )
                })
                .await
                {
                    Ok(Ok(paste::PasteOutcome::Pasted)) => pasted = true,
                    Ok(Ok(paste::PasteOutcome::CopiedFallback))
                    | Ok(Err(_))
                    | Err(_) => {
                        paste_notice = Some(engine::format_paste_fallback(&settings.locale));
                    }
                }
            }
            if !session_is_current(&app, session) {
                return;
            }
            let model = if result.model.trim().is_empty() {
                engine::history_model_label(&settings.model_path)
            } else {
                result.model.clone()
            };
            let mut item = HistoryItem::new(
                result.text.clone(),
                duration_ms,
                result.latency_ms,
                model,
                pasted,
            );
            {
                let state = app.state::<AppState>();
                if let Some(bytes) = wav_for_cache {
                    let cache_dir = state.paths.audio_cache_dir();
                    if config::ensure_dir(&cache_dir).is_ok() {
                        let filename = format!("{}.wav", item.id);
                        if std::fs::write(cache_dir.join(&filename), bytes).is_ok() {
                            item.audio_file = Some(filename);
                        }
                    }
                }
                let mut history = lock(&state.history);
                config::push_history(&mut history, item);
                config::prune_audio_cache(&state.paths, &history);
                let _ = config::save_history(&state.paths, &history);
            }
            let _ = app.emit("whisperflow://history-updated", ());
            emit_state(
                &app,
                "done",
                &result.text,
                paste_notice,
                duration_ms,
                pasted,
            );
            collapse_island_if_needed(&app, IslandMode::Toast, true);
            schedule_return_to_idle(&app, 1500);
        }
        Err(error) => {
            if !session_is_current(&app, session) {
                return;
            }
            emit_state(&app, "error", "", Some(error), duration_ms, false);
            collapse_island_if_needed(&app, IslandMode::Toast, true);
            schedule_return_to_idle(&app, 2600);
        }
    }
}

fn toggle_engine(app: &AppHandle) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let settings = lock(&app.state::<AppState>().settings).clone();
        let managed = lock(&app.state::<AppState>().engine)
            .status(&settings.asr_mode, false)
            .managed_by_self;
        if managed {
            let handle = app.clone();
            let result = tauri::async_runtime::spawn_blocking(move || {
                let state = handle.state::<AppState>();
                let child = lock(&state.engine).take_child();
                if let Some(child) = child {
                    engine::shutdown_child(child);
                }
                Ok::<(), String>(())
            })
            .await;
            match result {
                Ok(Ok(())) => emit_engine_status(&app).await,
                Ok(Err(error)) => {
                    eprintln!("whisper-flow engine stop failed: {error}");
                    emit_engine_status(&app).await;
                }
                Err(error) => {
                    eprintln!("whisper-flow engine toggle join failed: {error}");
                    emit_engine_status(&app).await;
                }
            }
            return;
        }
        if engine::check_asr_health(&settings.asr_url()).await.ok {
            emit_engine_status(&app).await;
            return;
        }
        let handle = app.clone();
        let result = tauri::async_runtime::spawn_blocking(move || {
            let state = handle.state::<AppState>();
            let settings = lock(&state.settings).clone();
            let mut engine = lock(&state.engine);
            engine.start(&settings)
        })
        .await;
        match result {
            Ok(Ok(_)) => {
                emit_engine_status(&app).await;
            }
            Ok(Err(error)) => {
                eprintln!("whisper-flow engine start failed: {error}");
                emit_engine_status(&app).await;
            }
            Err(error) => {
                eprintln!("whisper-flow engine toggle join failed: {error}");
                emit_engine_status(&app).await;
            }
        }
    });
}

fn register_hotkey(app: &AppHandle, hotkey: &str) -> Result<(), String> {
    let shortcut: Shortcut = hotkey
        .parse()
        .map_err(|e| format!("invalid hotkey '{hotkey}': {e}"))?;
    let gs = app.global_shortcut();
    gs.unregister_all().map_err(|e| e.to_string())?;
    gs.on_shortcut(shortcut, |app, _shortcut, event| {
        let mode = lock(&app.state::<AppState>().settings).trigger_mode.clone();
        match event.state {
            ShortcutState::Pressed => {
                if mode == "push_to_talk" {
                    start_recording(app, false);
                } else {
                    toggle_recording(app, false);
                }
            }
            ShortcutState::Released => {
                if mode == "push_to_talk" {
                    stop_and_transcribe(app);
                }
            }
        }
    })
    .map_err(|e| e.to_string())
}

fn tray_copy(locale: &str) -> [&'static str; 4] {
    if engine::is_english_locale(locale) {
        [
            "Start / Stop Dictation",
            "Toggle Dynamic Island",
            "Start / Stop Voice Engine",
            "Quit WhisperFlow",
        ]
    } else {
        [
            "开始/停止听写",
            "展开/收起灵动岛",
            "启动/停止语音引擎",
            "退出 WhisperFlow",
        ]
    }
}

fn build_tray_menu(app: &AppHandle, locale: &str) -> tauri::Result<Menu<Wry>> {
    let [dictation, island, engine_item, quit] = tray_copy(locale);
    let dictation = MenuItem::with_id(app, "dictation", dictation, true, None::<&str>)?;
    let island = MenuItem::with_id(app, "island", island, true, None::<&str>)?;
    let engine_item = MenuItem::with_id(app, "engine", engine_item, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", quit, true, None::<&str>)?;
    Menu::with_items(
        app,
        &[&dictation, &island, &engine_item, &separator, &quit],
    )
}

fn apply_tray_locale(app: &AppHandle, locale: &str) {
    if let Ok(menu) = build_tray_menu(app, locale) {
        if let Some(tray) = app.tray_by_id("main") {
            let _ = tray.set_menu(Some(menu));
        }
    }
}

fn setup_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let locale = lock(&app.state::<AppState>().settings).locale.clone();
    let menu = build_tray_menu(app.handle(), &locale)?;
    let icon = app
        .default_window_icon()
        .cloned()
        .ok_or("missing default window icon")?;
    TrayIconBuilder::with_id("main")
        .icon(icon)
        .menu(&menu)
        .tooltip("WhisperFlow")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id.as_ref() {
            "dictation" => toggle_recording(app, false),
            "island" => toggle_island_expanded(app),
            "engine" => toggle_engine(app),
            "quit" => app.exit(0),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                toggle_island_expanded(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

#[tauri::command]
fn get_settings(state: State<AppState>) -> AppSettings {
    lock(&state.settings).clone()
}

#[tauri::command]
fn update_settings(
    app: AppHandle,
    state: State<AppState>,
    settings: AppSettings,
) -> Result<AppSettings, String> {
    let previous = lock(&state.settings).clone();
    let settings = settings.synced_for_persist();
    if settings.hotkey != previous.hotkey {
        if let Err(error) = register_hotkey(&app, &settings.hotkey) {
            let _ = register_hotkey(&app, &previous.hotkey);
            return Err(error);
        }
    }
    settings.save(&state.paths)?;
    *lock(&state.settings) = settings.clone();
    if settings.locale != previous.locale {
        apply_tray_locale(&app, &settings.locale);
        let _ = app.emit(LOCALE_EVENT, settings.locale.clone());
    }
    if settings.island_dock != previous.island_dock {
        let mode = lock(&state.island_ctrl).mode;
        apply_island_mode(&app, mode, true);
    }
    Ok(settings)
}

#[tauri::command]
fn get_history(state: State<AppState>) -> Vec<HistoryItem> {
    lock(&state.history).clone()
}

#[tauri::command]
fn clear_history(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    lock(&state.history).clear();
    config::prune_audio_cache(&state.paths, &[]);
    config::save_history(&state.paths, &[])?;
    let _ = app.emit("whisperflow://history-updated", ());
    Ok(())
}

#[tauri::command]
fn delete_history_item(app: AppHandle, state: State<AppState>, id: String) -> Result<(), String> {
    {
        let mut history = lock(&state.history);
        config::delete_history_item(&mut history, &id);
        config::prune_audio_cache(&state.paths, &history);
        config::save_history(&state.paths, &history)?;
    }
    let _ = app.emit("whisperflow://history-updated", ());
    Ok(())
}

#[tauri::command(rename_all = "snake_case")]
async fn send_history_feedback(
    app: AppHandle,
    id: String,
    corrected_text: Option<String>,
) -> Result<(), String> {
    let (asr_url, locale, original, corrected, audio_wav) = {
        let state = app.state::<AppState>();
        let settings = lock(&state.settings);
        let url = settings.asr_url();
        let locale = settings.locale.clone();
        drop(settings);
        let mut history = lock(&state.history);
        let item = history
            .iter_mut()
            .find(|item| item.id == id)
            .ok_or_else(|| "history item not found".to_string())?;
        let original = item.text.clone();
        let corrected = corrected_text
            .as_deref()
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(ToString::to_string)
            .filter(|text| !text.is_empty())
            .unwrap_or_else(|| item.edited_text.clone());
        if corrected.trim().is_empty() {
            return Err("no corrected text".into());
        }
        item.edited_text = corrected.clone();
        let audio_wav = item.audio_file.as_ref().and_then(|name| {
            let path = state.paths.audio_cache_dir().join(name);
            std::fs::read(path).ok().filter(|bytes| !bytes.is_empty())
        });
        (url, locale, original, corrected, audio_wav)
    };
    engine::send_feedback(&asr_url, &original, &corrected, audio_wav, &locale).await?;
    {
        let state = app.state::<AppState>();
        let mut history = lock(&state.history);
        if let Some(item) = history.iter_mut().find(|item| item.id == id) {
            item.feedback_sent = true;
        }
        config::save_history(&state.paths, &history)?;
    }
    let _ = app.emit("whisperflow://history-updated", ());
    Ok(())
}

#[tauri::command]
fn get_dictation_state(state: State<AppState>) -> StateSnapshot {
    live_snapshot(&state)
}

#[tauri::command]
fn toggle_dictation(app: AppHandle) -> StateSnapshot {
    // Dynamic Island collapses and returns foreground focus to the user's app before
    // transcription completes, so UI-triggered dictation auto-pastes seamlessly.
    toggle_recording(&app, false);
    live_snapshot(&app.state::<AppState>())
}

#[tauri::command]
fn cancel_dictation(app: AppHandle) -> StateSnapshot {
    cancel_recording(&app);
    live_snapshot(&app.state::<AppState>())
}

#[tauri::command]
fn discover_voice_engine() -> models::DiscoverResult {
    engine::discover_models()
}

#[tauri::command]
async fn get_voice_engine_status(app: AppHandle) -> engine::EngineStatus {
    current_engine_status(&app).await
}

#[tauri::command]
async fn start_voice_engine(app: AppHandle) -> Result<engine::EngineStatus, String> {
    let settings = lock(&app.state::<AppState>().settings).clone();
    if engine::check_asr_health(&settings.asr_url()).await.ok {
        let status = current_engine_status(&app).await;
        let _ = app.emit(ENGINE_EVENT, status.clone());
        return Ok(status);
    }
    let handle = app.clone();
    let result = tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        let settings = lock(&state.settings).clone();
        let mut engine = lock(&state.engine);
        engine.start(&settings)
    })
    .await
    .map_err(|e| format!("engine start join: {e}"))?;
    match result {
        Ok(_) => {
            let status = current_engine_status(&app).await;
            let _ = app.emit(ENGINE_EVENT, status.clone());
            Ok(status)
        }
        Err(error) => {
            let locale = lock(&app.state::<AppState>().settings).locale.clone();
            Err(engine::format_engine_start_error(&error, &locale))
        }
    }
}

#[tauri::command]
async fn stop_voice_engine(app: AppHandle) -> engine::EngineStatus {
    let handle = app.clone();
    let _ = tauri::async_runtime::spawn_blocking(move || {
        let state = handle.state::<AppState>();
        let child = lock(&state.engine).take_child();
        if let Some(child) = child {
            engine::shutdown_child(child);
        }
    })
    .await;
    let status = current_engine_status(&app).await;
    let _ = app.emit(ENGINE_EVENT, status.clone());
    status
}

#[tauri::command]
async fn check_asr_health(app: AppHandle) -> Result<engine::HealthStatus, String> {
    let url = lock(&app.state::<AppState>().settings).asr_url();
    Ok(engine::check_asr_health(&url).await)
}

#[tauri::command]
async fn check_kora_glossary(app: AppHandle) -> Result<String, String> {
    let (url, locale) = {
        let state = app.state::<AppState>();
        let settings = lock(&state.settings);
        (
            settings.kora_server_url.clone(),
            settings.locale.clone(),
        )
    };
    match engine::fetch_kora_glossary(&url).await {
        Ok(text) => Ok(text),
        Err(_) => Err(engine::format_kora_offline(&locale)),
    }
}

#[tauri::command]
async fn pick_folder(state: State<'_, AppState>) -> Result<Option<String>, String> {
    state.dialog_open.store(true, Ordering::SeqCst);
    let _guard = FlagGuard {
        flag: &state.dialog_open,
    };
    let folder = rfd::AsyncFileDialog::new().pick_folder().await;
    Ok(folder.map(|handle| handle.path().to_string_lossy().into_owned()))
}

fn format_enroll_busy(locale: &str, recording: bool) -> String {
    if engine::is_english_locale(locale) {
        if recording {
            "Finish dictation before enrolling a speaker.".into()
        } else {
            "Speaker enrollment is already in progress.".into()
        }
    } else if recording {
        "正在听写，请先结束后再录入声纹".into()
    } else {
        "声纹录入正在进行中，请稍候".into()
    }
}

fn format_island_mode_error(locale: &str) -> String {
    if engine::is_english_locale(locale) {
        "Unknown Dynamic Island mode".into()
    } else {
        "未知的灵动岛模式".into()
    }
}

fn format_island_save_error(locale: &str) -> String {
    if engine::is_english_locale(locale) {
        "Could not save dock position".into()
    } else {
        "无法保存灵动岛停靠位置，请稍后重试".into()
    }
}

fn format_repaste_busy_error(locale: &str) -> String {
    if engine::is_english_locale(locale) {
        "Finish dictation before re-pasting.".into()
    } else {
        "正在听写中，请先结束后再重新粘贴".into()
    }
}

#[tauri::command]
fn get_island_layout(state: State<AppState>) -> IslandLayoutPayload {
    IslandLayoutPayload {
        mode: lock(&state.island_ctrl).mode,
        dock: config::normalize_island_dock(&lock(&state.settings).island_dock),
    }
}

#[tauri::command]
fn set_island_mode(
    app: AppHandle,
    mode: String,
    immediate: Option<bool>,
) -> Result<IslandLayoutPayload, String> {
    let parsed = IslandMode::parse(&mode).ok_or_else(|| {
        format_island_mode_error(&lock(&app.state::<AppState>().settings).locale)
    })?;
    Ok(apply_island_mode(
        &app,
        parsed,
        immediate.unwrap_or(true),
    ))
}

#[tauri::command]
fn snap_island_dock(app: AppHandle, dock: Option<String>) -> Result<IslandLayoutPayload, String> {
    let chosen = if let Some(value) = dock {
        config::normalize_island_dock(&value)
    } else {
        let window = island_window(&app).ok_or_else(|| {
            format_island_mode_error(&lock(&app.state::<AppState>().settings).locale)
        })?;
        let monitor = island_monitor(&window).ok_or_else(|| {
            format_island_mode_error(&lock(&app.state::<AppState>().settings).locale)
        })?;
        let scale = {
            let value = monitor.scale_factor();
            if value > 0.0 {
                value
            } else {
                1.0
            }
        };
        let position = window.outer_position().map_err(|_| {
            format_island_mode_error(&lock(&app.state::<AppState>().settings).locale)
        })?;
        let size = window.outer_size().map_err(|_| {
            format_island_mode_error(&lock(&app.state::<AppState>().settings).locale)
        })?;
        let (_, work_y, _, work_h) = logical_work_area(&monitor);
        choose_dock_from_position(
            f64::from(position.y) / scale,
            f64::from(size.height) / scale,
            work_y,
            work_h,
        )
        .to_string()
    };
    {
        let state = app.state::<AppState>();
        let mut settings = lock(&state.settings);
        let locale = settings.locale.clone();
        settings.island_dock = chosen;
        let synced = settings.clone().synced_for_persist();
        synced
            .save(&state.paths)
            .map_err(|_| format_island_save_error(&locale))?;
        *settings = synced;
    }
    let mode = lock(&app.state::<AppState>().island_ctrl).mode;
    Ok(apply_island_mode(&app, mode, true))
}

#[tauri::command]
async fn repaste_history_text(app: AppHandle, text: String) -> Result<bool, String> {
    if text.trim().is_empty() {
        return Ok(false);
    }
    {
        let state = app.state::<AppState>();
        let phase = lock(&state.snapshot).state.clone();
        if !can_repaste_in_phase(&phase) {
            let locale = lock(&state.settings).locale.clone();
            return Err(format_repaste_busy_error(&locale));
        }
    }
    apply_island_mode(&app, IslandMode::Idle, true);
    tokio::time::sleep(Duration::from_millis(120)).await;
    {
        let state = app.state::<AppState>();
        let phase = lock(&state.snapshot).state.clone();
        if !can_repaste_in_phase(&phase) {
            let locale = lock(&state.settings).locale.clone();
            return Err(format_repaste_busy_error(&locale));
        }
    }
    let (restore, restore_ms) = {
        let state = app.state::<AppState>();
        let settings = lock(&state.settings);
        (
            settings.restore_clipboard,
            settings.clipboard_restore_ms.clamp(50, 2_000),
        )
    };
    let paste_text = text.clone();
    let pasted = match tauri::async_runtime::spawn_blocking(move || {
        paste::paste_text_at_cursor(
            &paste_text,
            paste::PasteOptions {
                restore_clipboard: restore,
                restore_delay: Duration::from_millis(restore_ms),
                simulate_keys: true,
            },
        )
    })
    .await
    {
        Ok(Ok(paste::PasteOutcome::Pasted)) => true,
        Ok(Ok(paste::PasteOutcome::CopiedFallback)) | Ok(Err(_)) | Err(_) => false,
    };
    let phase = lock(&app.state::<AppState>().snapshot).state.clone();
    if phase != "recording" && phase != "transcribing" {
        let locale = lock(&app.state::<AppState>().settings).locale.clone();
        let notice = if pasted {
            None
        } else {
            Some(engine::format_paste_fallback(&locale))
        };
        emit_state(&app, "done", &text, notice, 0, pasted);
        collapse_island_if_needed(&app, IslandMode::Toast, true);
        schedule_return_to_idle(&app, 1500);
    }
    Ok(pasted)
}

#[tauri::command]
async fn list_speaker_profiles(app: AppHandle) -> Result<Vec<engine::SpeakerProfile>, String> {
    let (url, locale) = {
        let state = app.state::<AppState>();
        let settings = lock(&state.settings);
        (settings.asr_url(), settings.locale.clone())
    };
    engine::list_speakers(&url, &locale).await
}

#[tauri::command(rename_all = "snake_case")]
async fn enroll_speaker_profile(
    app: AppHandle,
    name: String,
    duration_secs: Option<u64>,
) -> Result<engine::SpeakerProfile, String> {
    let locale = lock(&app.state::<AppState>().settings).locale.clone();
    {
        let state = app.state::<AppState>();
        let snap = lock(&state.snapshot);
        if let Err(recording) = try_begin_enrollment(&snap, &state.enrolling_speaker) {
            return Err(format_enroll_busy(&locale, recording));
        }
    }
    let enroll_state = app.state::<AppState>();
    let _guard = FlagGuard {
        flag: &enroll_state.enrolling_speaker,
    };
    if !engine::is_valid_enroll_speaker_name(&name) {
        return Err(engine::format_speaker_name_error(&locale));
    }
    let settings = lock(&app.state::<AppState>().settings).clone();
    if settings.asr_mode == "managed" {
        ensure_managed_engine_ready(
            &app,
            &settings,
            Duration::from_millis(400),
            Duration::from_secs(18),
            None,
        )
        .await?;
    }
    let duration = duration_secs.unwrap_or(4).clamp(2, 10);
    let app_level = app.clone();
    let recorder = tauri::async_runtime::spawn_blocking(move || {
        audio::AudioRecorder::start(
            move |level, bars| {
                let _ = app_level.emit("whisperflow://level", LevelPayload { level, bars });
            },
            move |_error| {},
        )
    })
    .await
    .map_err(|error| audio::format_audio_user_error(&format!("audio thread: {error}"), &locale))?
    .map_err(|error| audio::format_audio_user_error(&error, &locale))?;
    tokio::time::sleep(Duration::from_secs(duration)).await;
    let encoded = tauri::async_runtime::spawn_blocking(move || recorder.stop_and_encode_wav())
        .await
        .map_err(|error| audio::format_audio_user_error(&format!("encode join: {error}"), &locale))?;
    let (wav, _) = encoded.map_err(|error| error.to_user_message(&locale))?;
    let profile = engine::enroll_speaker_wav(&settings.asr_url(), name.trim(), wav, &locale).await?;
    {
        let state = app.state::<AppState>();
        let mut current = lock(&state.settings);
        current.speaker_profile = profile.name.clone();
        let synced = current.clone().synced_for_persist();
        synced.save(&state.paths)?;
        *current = synced;
    }
    Ok(profile)
}

#[tauri::command(rename_all = "snake_case")]
async fn delete_speaker_profile(app: AppHandle, name: String) -> Result<(), String> {
    let (url, locale) = {
        let state = app.state::<AppState>();
        let settings = lock(&state.settings);
        (settings.asr_url(), settings.locale.clone())
    };
    engine::delete_speaker(&url, &name, &locale).await?;
    {
        let state = app.state::<AppState>();
        let mut settings = lock(&state.settings);
        if settings.speaker_profile == name.trim() || settings.speaker_profile == name {
            settings.speaker_profile.clear();
            let synced = settings.clone().synced_for_persist();
            synced.save(&state.paths)?;
            *settings = synced;
        }
    }
    Ok(())
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    paste::copy_text(&text)
}

#[tauri::command]
fn get_gpu_info() -> models::GpuInfo {
    models::probe_gpu_info()
}

#[tauri::command]
async fn fetch_model_hub(app: AppHandle) -> models::ModelHubSnapshot {
    let (repo_id, preferred_mirror, model_path, models_dir) = {
        let state = app.state::<AppState>();
        let settings = lock(&state.settings);
        (
            settings.hub_repo_id.clone(),
            settings.preferred_mirror.clone(),
            settings.model_path.clone(),
            state.paths.models_dir(),
        )
    };
    models::fetch_model_hub(&repo_id, &preferred_mirror, &model_path, &models_dir).await
}

#[tauri::command(rename_all = "snake_case")]
async fn download_hub_model(app: AppHandle, model_id: String) -> Result<String, String> {
    let (repo_id, preferred_mirror, locale, models_dir, cancel) = {
        let state = app.state::<AppState>();
        state.download_cancel.store(false, Ordering::SeqCst);
        let settings = lock(&state.settings);
        (
            settings.hub_repo_id.clone(),
            settings.preferred_mirror.clone(),
            settings.locale.clone(),
            state.paths.models_dir(),
            Arc::clone(&state.download_cancel),
        )
    };
    let emit_app = app.clone();
    let result = models::download_hub_model(
        &repo_id,
        &model_id,
        &preferred_mirror,
        &models_dir,
        &locale,
        cancel,
        move |progress| {
            let _ = emit_app.emit(DOWNLOAD_EVENT, progress);
        },
    )
    .await;
    match result {
        Ok(path) => Ok(engine::strip_windows_prefix(&path.to_string_lossy())),
        Err(error) => Err(models::map_download_error(&error, &locale)),
    }
}

#[tauri::command]
fn cancel_model_download(state: State<AppState>) {
    state.download_cancel.store(true, Ordering::SeqCst);
}

#[tauri::command(rename_all = "snake_case")]
async fn switch_voice_model(
    app: AppHandle,
    model_path: String,
    model_name: Option<String>,
) -> Result<engine::HealthStatus, String> {
    let mut settings = lock(&app.state::<AppState>().settings).clone();
    let url = settings.asr_url();
    let need_managed_restart = {
        let gate = app.state::<EngineStartGate>();
        let _guard = gate.0.lock().await;
        let healthy = engine::check_asr_health(&url).await.ok;
        if !healthy {
            if settings.asr_mode != "managed" {
                persist_model_path(&app, &model_path)?;
                return Err(engine::format_transcribe_connect_error(
                    &settings.locale,
                    &url,
                ));
            }
            true
        } else {
            match engine::switch_model_in_place(
                &url,
                &model_path,
                model_name.as_deref(),
                &settings.locale,
            )
            .await?
            {
                engine::SwitchOutcome::Switched(health) => {
                    persist_model_path(&app, &model_path)?;
                    lock(&app.state::<AppState>().engine).set_model_path(model_path);
                    drop(_guard);
                    emit_engine_status(&app).await;
                    return Ok(health);
                }
                engine::SwitchOutcome::Unsupported => {
                    if settings.asr_mode != "managed" {
                        return Err(if engine::is_english_locale(&settings.locale) {
                            "This voice engine does not support in-place model switching.".into()
                        } else {
                            "当前语音引擎不支持原地切换模型".into()
                        });
                    }
                    let handle = app.clone();
                    let _ = tauri::async_runtime::spawn_blocking(move || {
                        let state = handle.state::<AppState>();
                        let child = lock(&state.engine).take_child();
                        if let Some(child) = child {
                            engine::shutdown_child(child);
                        }
                    })
                    .await;
                    true
                }
            }
        }
    };

    if need_managed_restart {
        persist_model_path(&app, &model_path)?;
        settings.model_path = model_path;
        ensure_managed_engine_ready(
            &app,
            &settings,
            Duration::from_millis(400),
            Duration::from_secs(60),
            None,
        )
        .await?;
        emit_engine_status(&app).await;
    }
    Ok(engine::check_asr_health(&settings.asr_url()).await)
}

fn persist_model_path(app: &AppHandle, model_path: &str) -> Result<(), String> {
    let state = app.state::<AppState>();
    let mut current = lock(&state.settings);
    current.model_path = model_path.to_string();
    let synced = current.clone().synced_for_persist();
    synced.save(&state.paths)?;
    *current = synced;
    Ok(())
}

#[tauri::command]
async fn sync_kora_asr_endpoint(app: AppHandle) -> Result<String, String> {
    let (kora_url, asr_url, locale) = {
        let state = app.state::<AppState>();
        let settings = lock(&state.settings);
        (
            settings.kora_server_url.clone(),
            settings.asr_url(),
            settings.locale.clone(),
        )
    };
    engine::sync_kora_asr_url(&kora_url, &asr_url, &locale).await
}

#[tauri::command(rename_all = "snake_case")]
async fn run_doctor(
    app: AppHandle,
    skip_sha256: Option<bool>,
) -> Result<doctor::DoctorReport, String> {
    let (settings, paths) = {
        let state = app.state::<AppState>();
        let settings = lock(&state.settings).clone();
        let paths = state.paths.clone();
        (settings, paths)
    };
    Ok(doctor::run_doctor(
        &settings,
        &paths,
        doctor::DoctorOptions {
            skip_sha256: skip_sha256.unwrap_or(false),
            locale_override: None,
        },
    )
    .await)
}

fn intercept_island_events(window: &Window, event: &WindowEvent) {
    if window.label() != ISLAND_WINDOW_LABEL {
        return;
    }
    match event {
        WindowEvent::CloseRequested { api, .. } => {
            api.prevent_close();
            apply_island_mode(window.app_handle(), IslandMode::Idle, true);
        }
        WindowEvent::Focused(false) => {
            let app = window.app_handle();
            let should_collapse = {
                let state = app.state::<AppState>();
                let ctrl = lock(&state.island_ctrl);
                let busy = state.dialog_open.load(Ordering::SeqCst)
                    || state.enrolling_speaker.load(Ordering::SeqCst);
                ctrl.should_collapse_on_blur(busy, Instant::now())
            };
            if should_collapse {
                apply_island_mode(app, IslandMode::Idle, false);
            }
        }
        WindowEvent::Moved(_) => {
            let app = window.app_handle();
            let state = app.state::<AppState>();
            if state.island_placing.load(Ordering::SeqCst) {
                return;
            }
            if lock(&state.island_ctrl).mode != IslandMode::Idle {
                return;
            }
            let gen = state.drag_snap_gen.fetch_add(1, Ordering::SeqCst) + 1;
            let app_snap = app.clone();
            tauri::async_runtime::spawn(async move {
                tokio::time::sleep(DRAG_SNAP_DEBOUNCE).await;
                let state = app_snap.state::<AppState>();
                if state.drag_snap_gen.load(Ordering::SeqCst) != gen {
                    return;
                }
                if lock(&state.island_ctrl).mode != IslandMode::Idle {
                    return;
                }
                let _ = snap_island_dock(app_snap.clone(), None);
            });
        }
        _ => {}
    }
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            apply_island_mode(app, IslandMode::Expanded, true);
        }))
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState::load())
        .manage(EngineStartGate(tokio::sync::Mutex::new(())))
        .setup(|app| {
            setup_tray(app)?;
            let hotkey = lock(&app.state::<AppState>().settings).hotkey.clone();
            if let Err(error) = register_hotkey(app.handle(), &hotkey) {
                eprintln!("whisper-flow hotkey register failed: {error}");
            }
            apply_island_mode(app.handle(), IslandMode::Idle, true);
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                auto_start_managed_engine(handle).await;
            });
            Ok(())
        })
        .on_window_event(intercept_island_events)
        .invoke_handler(tauri::generate_handler![
            get_settings,
            update_settings,
            get_history,
            clear_history,
            delete_history_item,
            send_history_feedback,
            get_dictation_state,
            toggle_dictation,
            cancel_dictation,
            discover_voice_engine,
            get_voice_engine_status,
            start_voice_engine,
            stop_voice_engine,
            check_asr_health,
            check_kora_glossary,
            pick_folder,
            copy_to_clipboard,
            get_gpu_info,
            fetch_model_hub,
            download_hub_model,
            cancel_model_download,
            switch_voice_model,
            sync_kora_asr_endpoint,
            get_island_layout,
            set_island_mode,
            snap_island_dock,
            repaste_history_text,
            list_speaker_profiles,
            enroll_speaker_profile,
            delete_speaker_profile,
            run_doctor
        ])
        .build(tauri::generate_context!())
        .expect("error while building WhisperFlow");

    app.run(|app_handle, event| {
        if let RunEvent::Exit = event {
            if let Some(state) = app_handle.try_state::<AppState>() {
                state.transcribe_gen.fetch_add(1, Ordering::SeqCst);
                state.pending_stop.store(true, Ordering::SeqCst);
                let _ = lock(&state.recorder).take();
                let child = lock(&state.engine).take_child();
                if let Some(child) = child {
                    engine::shutdown_child(child);
                }
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancelled_session_does_not_surface_stale_mic_error() {
        assert!(should_surface_session_event(3, 3));
        assert!(!should_surface_session_event(4, 3));
        assert!(!should_surface_session_event(1, 0));
    }

    #[test]
    fn history_model_strips_ct2_export_dirname() {
        assert_eq!(
            engine::history_model_label(
                r"D:\hf_cache\exported\v6\exp13_v6_large_v3_grpo\ct2_int8_fp16",
            ),
            "exp13_v6_large_v3_grpo"
        );
        assert_eq!(
            engine::history_model_label(r"\\?\D:\models\soup_demo_mix\ct2_int8_fp16"),
            "soup_demo_mix"
        );
    }

    #[test]
    fn island_window_size_matches_mode_capsules() {
        assert_eq!(island_window_size(IslandMode::Idle), (180.0, 56.0));
        assert_eq!(island_window_size(IslandMode::Active), (344.0, 76.0));
        assert_eq!(island_window_size(IslandMode::Toast), (344.0, 76.0));
        assert_eq!(island_window_size(IslandMode::Expanded), (404.0, 468.0));
    }

    #[test]
    fn island_mode_parses_snake_case_names() {
        assert_eq!(IslandMode::parse("idle"), Some(IslandMode::Idle));
        assert_eq!(IslandMode::parse("ACTIVE"), Some(IslandMode::Active));
        assert_eq!(IslandMode::parse(" toast "), Some(IslandMode::Toast));
        assert_eq!(IslandMode::parse("expanded"), Some(IslandMode::Expanded));
        assert_eq!(IslandMode::parse("pill"), None);
        let encoded = serde_json::to_string(&IslandMode::Expanded).unwrap();
        assert_eq!(encoded, "\"expanded\"");
        let decoded: IslandMode = serde_json::from_str("\"toast\"").unwrap();
        assert_eq!(decoded, IslandMode::Toast);
    }

    #[test]
    fn compute_island_origin_anchors_top_and_bottom() {
        let (x, y) = compute_island_origin(0.0, 0.0, 1920.0, 1080.0, 180.0, 56.0, "top");
        assert_eq!(x, 870.0);
        assert_eq!(y, 6.0);
        let (bx, by) = compute_island_origin(0.0, 0.0, 1920.0, 1080.0, 180.0, 56.0, "bottom");
        assert_eq!(bx, 870.0);
        assert_eq!(by, 1018.0);
    }

    #[test]
    fn compute_island_origin_respects_monitor_offset_and_clamps() {
        let (x, y) = compute_island_origin(1920.0, 40.0, 1280.0, 800.0, 344.0, 76.0, "top");
        assert_eq!(x, 1920.0 + (1280.0 - 344.0) / 2.0);
        assert_eq!(y, 46.0);

        let (cx, cy) = compute_island_origin(100.0, 50.0, 120.0, 40.0, 180.0, 56.0, "top");
        assert_eq!(cx, 100.0);
        assert_eq!(cy, 50.0);

        let (bx, by) = compute_island_origin(0.0, 0.0, 200.0, 50.0, 180.0, 56.0, "bottom");
        assert_eq!(bx, 10.0);
        assert_eq!(by, 0.0);
    }

    #[test]
    fn choose_dock_from_position_uses_work_area_midline() {
        assert_eq!(choose_dock_from_position(6.0, 56.0, 0.0, 1080.0), "top");
        assert_eq!(choose_dock_from_position(1018.0, 56.0, 0.0, 1080.0), "bottom");
        assert_eq!(choose_dock_from_position(500.0, 80.0, 0.0, 1080.0), "bottom");
        assert_eq!(choose_dock_from_position(40.0, 56.0, 40.0, 800.0), "top");
    }

    #[test]
    fn island_controller_tracks_transitions_and_blur_grace() {
        let t0 = Instant::now();
        let mut ctrl = IslandController::default();
        assert!(!ctrl.transition(IslandMode::Expanded, t0));
        assert_eq!(ctrl.mode, IslandMode::Expanded);
        assert!(!ctrl.should_collapse_on_blur(false, t0 + Duration::from_millis(100)));
        assert!(!ctrl.should_collapse_on_blur(true, t0 + Duration::from_secs(1)));
        assert!(ctrl.should_collapse_on_blur(false, t0 + Duration::from_millis(300)));
        assert!(ctrl.transition(IslandMode::Idle, t0 + Duration::from_secs(1)));
        assert_eq!(ctrl.mode, IslandMode::Idle);
        assert!(ctrl.expanded_at.is_none());
        assert!(!ctrl.should_collapse_on_blur(false, t0 + Duration::from_secs(2)));
    }

    #[test]
    fn recording_and_speaker_enrollment_are_mutually_exclusive() {
        let mut snap = StateSnapshot::idle();
        let enrolling = AtomicBool::new(false);
        assert!(try_begin_enrollment(&snap, &enrolling).is_ok());
        assert!(enrolling.load(Ordering::SeqCst));
        assert!(!try_begin_recording(&mut snap, &enrolling));
        assert_eq!(snap.state, "idle");
        assert_eq!(try_begin_enrollment(&snap, &enrolling), Err(false));

        enrolling.store(false, Ordering::SeqCst);
        assert!(try_begin_recording(&mut snap, &enrolling));
        assert_eq!(snap.state, "recording");
        assert_eq!(try_begin_enrollment(&snap, &enrolling), Err(true));
        assert!(!enrolling.load(Ordering::SeqCst));
        assert!(!try_begin_recording(&mut snap, &enrolling));
    }

    #[test]
    fn repaste_is_blocked_during_active_dictation() {
        assert!(can_repaste_in_phase("idle"));
        assert!(can_repaste_in_phase("done"));
        assert!(can_repaste_in_phase("error"));
        assert!(!can_repaste_in_phase("recording"));
        assert!(!can_repaste_in_phase("transcribing"));
    }
}
