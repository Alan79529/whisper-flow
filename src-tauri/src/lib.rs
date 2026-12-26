#![forbid(unsafe_code)]

mod audio;
mod config;
mod context;
mod engine;
mod models;
mod paste;

use std::path::Path;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use serde::Serialize;
use tauri::menu::{Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, LogicalPosition, Manager, RunEvent, State, Window, WindowEvent, Wry,
};
use tauri_plugin_global_shortcut::{GlobalShortcutExt, Shortcut, ShortcutState};

use crate::config::{AppSettings, HistoryItem, Paths};

const ENGINE_EVENT: &str = "whisperflow://engine";
const LOCALE_EVENT: &str = "whisperflow://locale";
const STATE_EVENT: &str = "whisperflow://state";
const DOWNLOAD_EVENT: &str = "whisperflow://download-progress";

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
    state.from_ui.store(from_ui, Ordering::SeqCst);
    state.duration_capped.store(false, Ordering::SeqCst);
    state.hide_gen.fetch_add(1, Ordering::SeqCst);
    *lock(&state.started_at) = Some(Instant::now());
    *lock(&state.active_context) = context::detect_foreground_context();
    let session = state.transcribe_gen.fetch_add(1, Ordering::SeqCst) + 1;
    position_and_show_pill(app);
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
        schedule_hide(app, 2800);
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
            position_and_show_pill(&app_err);
            emit_state(&app_err, "error", "", Some(message), 0, false);
            schedule_hide(&app_err, 2800);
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
            position_and_show_pill(&app);
            emit_state(
                &app,
                "error",
                "",
                Some(audio::format_audio_user_error(&error, &locale)),
                0,
                false,
            );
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
                schedule_hide(&app, 2800);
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
                schedule_hide(&app, 2800);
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
    if let Some(pill) = app.get_webview_window("pill") {
        let _ = pill.hide();
    }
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
                    schedule_hide(&app, 2800);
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
            "Open Dashboard",
            "Start / Stop Voice Engine",
            "Quit WhisperFlow",
        ]
    } else {
        [
            "开始/停止听写",
            "打开控制面板",
            "启动/停止语音引擎",
            "退出 WhisperFlow",
        ]
    }
}

fn build_tray_menu(app: &AppHandle, locale: &str) -> tauri::Result<Menu<Wry>> {
    let [dictation, dashboard, engine_item, quit] = tray_copy(locale);
    let dictation = MenuItem::with_id(app, "dictation", dictation, true, None::<&str>)?;
    let dashboard = MenuItem::with_id(app, "dashboard", dashboard, true, None::<&str>)?;
    let engine_item = MenuItem::with_id(app, "engine", engine_item, true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let quit = MenuItem::with_id(app, "quit", quit, true, None::<&str>)?;
    Menu::with_items(
        app,
        &[&dictation, &dashboard, &engine_item, &separator, &quit],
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
    if settings.locale != previous.locale {
        apply_tray_locale(&app, &settings.locale);
        let _ = app.emit(LOCALE_EVENT, settings.locale.clone());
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
    toggle_recording(&app, true);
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
async fn pick_folder() -> Result<Option<String>, String> {
    let folder = rfd::AsyncFileDialog::new().pick_folder().await;
    Ok(folder.map(|handle| handle.path().to_string_lossy().into_owned()))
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
        .plugin(tauri_plugin_single_instance::init(|app, _argv, _cwd| {
            show_main(app);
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
            copy_to_clipboard,
            get_gpu_info,
            fetch_model_hub,
            download_hub_model,
            cancel_model_download,
            switch_voice_model,
            sync_kora_asr_endpoint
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
}
