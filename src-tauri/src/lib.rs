#![forbid(unsafe_code)]

mod audio;
mod config;
mod engine;
mod paste;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalPosition, Manager, RunEvent, State, Window, WindowEvent,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::config::{AppSettings, HistoryItem, Paths};

const ENGINE_EVENT: &str = "whisperflow://engine";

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
    started_at: Mutex<Option<Instant>>,
}

impl AppState {
    fn load() -> Self {
        let paths = config::default_paths();
        let _ = config::ensure_dir(&paths.root);
        let settings_existed = paths.settings_file().is_file();
        let mut settings = AppSettings::load(&paths);
        if settings.model_path.trim().is_empty() {
            let discovered = engine::discover_models();
            if let Some(path) = discovered.recommended_model {
                settings.model_path = path;
            }
            if Path::new(&discovered.repo_path).is_dir() {
                settings.repo_path = discovered.repo_path;
            }
            let _ = settings.save(&paths);
        } else if !settings_existed {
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
            started_at: Mutex::new(None),
        }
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

fn emit_engine_status(app: &AppHandle) {
    let state = app.state::<AppState>();
    let mode = lock(&state.settings).asr_mode.clone();
    let status = lock(&state.engine).status(&mode);
    let _ = app.emit(ENGINE_EVENT, status);
}

async fn ensure_managed_engine_ready(
    app: &AppHandle,
    settings: &AppSettings,
    poll_every: Duration,
    timeout: Duration,
    session: Option<u64>,
) -> bool {
    let url = settings.asr_url();
    if engine::check_asr_health(&url).await.ok {
        emit_engine_status(app);
        return true;
    }
    if settings.asr_mode != "managed" {
        return false;
    }
    if session.is_some_and(|id| !session_is_current(app, id)) {
        return false;
    }
    let running = {
        let state = app.state::<AppState>();
        let running = lock(&state.engine).status(&settings.asr_mode).running;
        running
    };
    if !running {
        let started = {
            let state = app.state::<AppState>();
            let started = lock(&state.engine).start(settings);
            started
        };
        if let Err(error) = started {
            eprintln!("whisper-flow engine start failed: {error}");
            return false;
        }
        emit_engine_status(app);
    }
    let deadline = Instant::now() + timeout;
    loop {
        if session.is_some_and(|id| !session_is_current(app, id)) {
            return false;
        }
        if engine::check_asr_health(&url).await.ok {
            emit_engine_status(app);
            return true;
        }
        if Instant::now() >= deadline {
            return false;
        }
        tokio::time::sleep(poll_every).await;
    }
}

async fn auto_start_managed_engine(app: AppHandle) {
    let settings = lock(&app.state::<AppState>().settings).clone();
    let health = engine::check_asr_health(&settings.asr_url()).await;
    if health.ok {
        emit_engine_status(&app);
        return;
    }
    if !engine::should_start_managed_engine(&settings, false) {
        return;
    }
    let _ = ensure_managed_engine_ready(
        &app,
        &settings,
        Duration::from_millis(500),
        Duration::from_secs(20),
        None,
    )
    .await;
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
    let _ = app.emit("whisperflow://state", snap);
}

fn show_main(app: &AppHandle) {
    if let Some(main) = app.get_webview_window("main") {
        let _ = main.unminimize();
        let _ = main.show();
        let _ = main.set_focus();
    }
}

fn position_and_show_pill(app: &AppHandle) {
    let Some(pill) = app.get_webview_window("pill") else {
        return;
    };
    if let Ok(Some(monitor)) = pill.primary_monitor() {
        let size = monitor.size();
        let scale = monitor.scale_factor();
        let width = f64::from(size.width) / scale;
        let height = f64::from(size.height) / scale;
        let x = (width - 280.0) / 2.0;
        let y = height - 110.0;
        let _ = pill.set_position(LogicalPosition::new(x, y));
    }
    let _ = pill.show();
}

fn schedule_hide(app: &AppHandle, delay_ms: u64) {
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
        if let Some(pill) = app.get_webview_window("pill") {
            let _ = pill.hide();
        }
    });
}

fn start_recording(app: &AppHandle) {
    let state = app.state::<AppState>();
    {
        let mut snap = lock(&state.snapshot);
        if snap.state == "recording" || snap.state == "transcribing" {
            return;
        }
        *snap = StateSnapshot {
            state: "recording".into(),
            text: String::new(),
            error: None,
            elapsed_ms: 0,
            pasted: false,
        };
    }
    state.pending_stop.store(false, Ordering::SeqCst);
    state.hide_gen.fetch_add(1, Ordering::SeqCst);
    *lock(&state.started_at) = Some(Instant::now());
    let session = state.transcribe_gen.load(Ordering::SeqCst);
    position_and_show_pill(app);
    let _ = app.emit("whisperflow://state", lock(&state.snapshot).clone());

    let app_thread = app.clone();
    if let Err(error) = std::thread::Builder::new()
        .name("whisper-flow-start-mic".into())
        .spawn(move || open_microphone(app_thread, session))
    {
        emit_state(
            app,
            "error",
            "",
            Some(format!("audio thread: {error}")),
            0,
            false,
        );
        schedule_hide(app, 2800);
    }
}

fn open_microphone(app: AppHandle, session: u64) {
    let app_cb = app.clone();
    match audio::AudioRecorder::start(move |level, bars| {
        let _ = app_cb.emit("whisperflow://level", LevelPayload { level, bars });
    }) {
        Ok(recorder) => {
            let state = app.state::<AppState>();
            if state.transcribe_gen.load(Ordering::SeqCst) != session {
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
            position_and_show_pill(&app);
            emit_state(&app, "error", "", Some(error), 0, false);
            schedule_hide(&app, 2800);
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
    emit_state(app, "transcribing", "", None, elapsed, false);
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let encoded = tauri::async_runtime::spawn_blocking(move || recorder.stop_and_encode_wav())
            .await;
        match encoded {
            Ok(Ok((wav, duration_ms))) => {
                complete_transcription(app, wav, duration_ms.max(elapsed), session).await;
            }
            Ok(Err(error)) => {
                emit_state(&app, "error", "", Some(error), elapsed, false);
                schedule_hide(&app, 2800);
            }
            Err(error) => {
                emit_state(
                    &app,
                    "error",
                    "",
                    Some(format!("encode join: {error}")),
                    elapsed,
                    false,
                );
                schedule_hide(&app, 2800);
            }
        }
    });
}

fn toggle_recording(app: &AppHandle) {
    let phase = lock(&app.state::<AppState>().snapshot).state.clone();
    if phase == "recording" {
        stop_and_transcribe(app);
    } else if phase != "transcribing" {
        start_recording(app);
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
    if let Some(pill) = app.get_webview_window("pill") {
        let _ = pill.hide();
    }
}

fn session_is_current(app: &AppHandle, session: u64) -> bool {
    app.state::<AppState>()
        .transcribe_gen
        .load(Ordering::SeqCst)
        == session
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
            let _ = ensure_managed_engine_ready(
                &app,
                &settings,
                Duration::from_millis(400),
                Duration::from_secs(18),
                Some(session),
            )
            .await;
            if !session_is_current(&app, session) {
                return;
            }
        }
    }
    match engine::transcribe_wav(wav, &settings).await {
        Ok(result) => {
            if !session_is_current(&app, session) {
                return;
            }
            let mut pasted = false;
            if settings.auto_paste && !result.text.is_empty() {
                let restore = settings.restore_clipboard;
                let text = result.text.clone();
                match tauri::async_runtime::spawn_blocking(move || {
                    paste::paste_text_at_cursor(&text, restore)
                })
                .await
                {
                    Ok(Ok(())) => pasted = true,
                    Ok(Err(error)) => eprintln!("whisper-flow paste failed: {error}"),
                    Err(error) => eprintln!("whisper-flow paste join failed: {error}"),
                }
            }
            if !session_is_current(&app, session) {
                return;
            }
            let model = Path::new(&settings.model_path)
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| settings.model_path.clone());
            let item = HistoryItem::new(
                result.text.clone(),
                duration_ms,
                result.latency_ms,
                model,
                pasted,
            );
            {
                let state = app.state::<AppState>();
                let mut history = lock(&state.history);
                config::push_history(&mut history, item);
                let _ = config::save_history(&state.paths, &history);
            }
            let _ = app.emit("whisperflow://history-updated", ());
            emit_state(&app, "done", &result.text, None, duration_ms, pasted);
            schedule_hide(&app, 1800);
        }
        Err(error) => {
            if !session_is_current(&app, session) {
                return;
            }
            emit_state(&app, "error", "", Some(error), duration_ms, false);
            schedule_hide(&app, 2800);
        }
    }
}

fn toggle_engine(app: &AppHandle) {
    let state = app.state::<AppState>();
    let settings = lock(&state.settings).clone();
    let running = lock(&state.engine).status(&settings.asr_mode).running;
    if running {
        let child = lock(&state.engine).take_child();
        if let Some(child) = child {
            engine::shutdown_child(child);
        }
    } else if let Err(error) = lock(&state.engine).start(&settings) {
        eprintln!("whisper-flow engine start failed: {error}");
        return;
    }
    emit_engine_status(app);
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
                    start_recording(app);
                } else {
                    toggle_recording(app);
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

fn setup_tray(app: &tauri::App) -> Result<(), Box<dyn std::error::Error>> {
    let dictation = MenuItem::with_id(app, "dictation", "Start / Stop Dictation", true, None::<&str>)?;
    let dashboard = MenuItem::with_id(app, "dashboard", "Open Dashboard", true, None::<&str>)?;
    let engine_item =
        MenuItem::with_id(app, "engine", "Start / Stop Voice Engine", true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", "Quit WhisperFlow", true, None::<&str>)?;
    let menu = Menu::with_items(
        app,
        &[&dictation, &dashboard, &engine_item, &separator, &quit],
    )?;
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
            "dictation" => toggle_recording(app),
            "dashboard" => show_main(app),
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
                show_main(tray.app_handle());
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
    Ok(settings)
}

#[tauri::command]
fn get_history(state: State<AppState>) -> Vec<HistoryItem> {
    lock(&state.history).clone()
}

#[tauri::command]
fn clear_history(app: AppHandle, state: State<AppState>) -> Result<(), String> {
    lock(&state.history).clear();
    config::save_history(&state.paths, &[])?;
    let _ = app.emit("whisperflow://history-updated", ());
    Ok(())
}

#[tauri::command]
fn delete_history_item(app: AppHandle, state: State<AppState>, id: String) -> Result<(), String> {
    {
        let mut history = lock(&state.history);
        config::delete_history_item(&mut history, &id);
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
    let (asr_url, original, corrected) = {
        let state = app.state::<AppState>();
        let url = lock(&state.settings).asr_url();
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
        (url, original, corrected)
    };
    engine::send_feedback(&asr_url, &original, &corrected).await?;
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
    toggle_recording(&app);
    live_snapshot(&app.state::<AppState>())
}

#[tauri::command]
fn cancel_dictation(app: AppHandle) -> StateSnapshot {
    cancel_recording(&app);
    live_snapshot(&app.state::<AppState>())
}

#[tauri::command]
fn discover_voice_engine() -> engine::DiscoverResult {
    engine::discover_models()
}

#[tauri::command]
fn get_voice_engine_status(state: State<AppState>) -> engine::EngineStatus {
    let mode = lock(&state.settings).asr_mode.clone();
    lock(&state.engine).status(&mode)
}

#[tauri::command]
fn start_voice_engine(app: AppHandle, state: State<AppState>) -> Result<engine::EngineStatus, String> {
    let settings = lock(&state.settings).clone();
    let previous = lock(&state.engine).take_child();
    if let Some(child) = previous {
        engine::shutdown_child(child);
    }
    let status = lock(&state.engine).start(&settings)?;
    let _ = app.emit(ENGINE_EVENT, status.clone());
    Ok(status)
}

#[tauri::command]
fn stop_voice_engine(app: AppHandle, state: State<AppState>) -> engine::EngineStatus {
    let mode = lock(&state.settings).asr_mode.clone();
    let child = lock(&state.engine).take_child();
    if let Some(child) = child {
        engine::shutdown_child(child);
    }
    let status = lock(&state.engine).status(&mode);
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
    let url = lock(&app.state::<AppState>().settings).kora_server_url.clone();
    Ok(engine::fetch_kora_glossary(&url).await)
}

#[tauri::command]
async fn pick_folder() -> Result<Option<String>, String> {
    let folder = rfd::AsyncFileDialog::new().pick_folder().await;
    Ok(folder.map(|handle| handle.path().to_string_lossy().into_owned()))
}

#[tauri::command]
fn copy_to_clipboard(text: String) -> Result<(), String> {
    paste::copy_text(&text)
}

fn intercept_main_close(window: &Window, event: &WindowEvent) {
    if window.label() == "main" {
        if let WindowEvent::CloseRequested { api, .. } = event {
            api.prevent_close();
            let _ = window.hide();
        }
    }
}

pub fn run() {
    let app = tauri::Builder::default()
        .plugin(tauri_plugin_global_shortcut::Builder::new().build())
        .manage(AppState::load())
        .setup(|app| {
            setup_tray(app)?;
            let hotkey = lock(&app.state::<AppState>().settings).hotkey.clone();
            if let Err(error) = register_hotkey(app.handle(), &hotkey) {
                eprintln!("whisper-flow hotkey register failed: {error}");
            }
            let handle = app.handle().clone();
            tauri::async_runtime::spawn(async move {
                auto_start_managed_engine(handle).await;
            });
            Ok(())
        })
        .on_window_event(intercept_main_close)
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
            copy_to_clipboard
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
