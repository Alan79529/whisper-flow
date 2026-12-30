#![forbid(unsafe_code)]

//! Deterministic race and interleaving coverage for `whisper_flow_lib::state_machine`.
//!
//! These tests drive the pure state machine with explicit `now_ms` values and
//! generation counters. They never sleep and never perform I/O.

use whisper_flow_lib::state_machine::{
    decide_engine_toggle, decide_engine_wake_step, decide_model_switch, plan_dictation_paste,
    plan_repaste, should_restore_clipboard, should_shutdown_on_exit, AppStateMachine, AsrMode,
    ClipboardBackupKind, DictationPhase, Effect, EngineOwnership, EngineToggleAction,
    EnrollmentBusyReason, Event, IslandMode, SwitchAction, SwitchProbe, TriggerMode, WakeDecision,
    WakeStepInput, COLLAPSE_SHRINK_DELAY_MS, DONE_TOAST_DELAY_MS, DRAG_SNAP_DEBOUNCE_MS,
    EXPAND_BLUR_GRACE_MS, REPASTE_FOCUS_YIELD_MS,
};

fn handle(sm: &mut AppStateMachine, event: Event) -> Vec<Effect> {
    let effects = sm.handle(event);
    assert_focus_invariant(&effects);
    effects
}

fn assert_focus_invariant(effects: &[Effect]) {
    for effect in effects {
        match effect {
            Effect::ApplyIslandWindow {
                target, focusable, ..
            } => {
                assert_eq!(
                    *focusable,
                    *target == IslandMode::Expanded,
                    "ApplyIslandWindow must keep focusable == (mode == Expanded)"
                );
            }
            Effect::CompleteDeferredCollapse {
                mode, focusable, ..
            } => {
                assert_eq!(
                    *focusable,
                    *mode == IslandMode::Expanded,
                    "CompleteDeferredCollapse must keep focusable == (mode == Expanded)"
                );
            }
            _ => {}
        }
    }
}

fn mic_session(effects: &[Effect]) -> u64 {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::OpenMicrophone { session } => Some(*session),
            _ => None,
        })
        .expect("recording start must open the microphone")
}

fn last_apply(effects: &[Effect]) -> &Effect {
    effects
        .iter()
        .rev()
        .find(|effect| matches!(effect, Effect::ApplyIslandWindow { .. }))
        .expect("expected ApplyIslandWindow")
}

fn has_store_recorder(effects: &[Effect]) -> bool {
    effects
        .iter()
        .any(|effect| matches!(effect, Effect::StoreRecorder))
}

fn start_ptt(sm: &mut AppStateMachine, now_ms: u64) -> (u64, Vec<Effect>) {
    let effects = handle(
        sm,
        Event::HotkeyPressed {
            trigger_mode: TriggerMode::PushToTalk,
            now_ms,
        },
    );
    (mic_session(&effects), effects)
}

fn start_ui(sm: &mut AppStateMachine, now_ms: u64) -> (u64, Vec<Effect>) {
    let effects = handle(
        sm,
        Event::StartRecording {
            from_ui: true,
            now_ms,
        },
    );
    (mic_session(&effects), effects)
}

fn expand(sm: &mut AppStateMachine, now_ms: u64) -> Vec<Effect> {
    handle(
        sm,
        Event::SetIslandMode {
            target: IslandMode::Expanded,
            immediate_shrink: true,
            now_ms,
        },
    )
}

fn finish_ok(sm: &mut AppStateMachine, session: u64, now_ms: u64) -> Vec<Effect> {
    handle(
        sm,
        Event::TranscriptionFinished {
            session,
            text: "hello".into(),
            duration_ms: 400,
            pasted: true,
            paste_notice: None,
            now_ms,
        },
    )
}

fn hide_gen_from(effects: &[Effect]) -> u64 {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::ScheduleReturnToIdle { gen, .. } => Some(*gen),
            _ => None,
        })
        .expect("toast must schedule return-to-idle")
}

fn island_gen_from(effects: &[Effect]) -> u64 {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::ApplyIslandWindow { gen, .. } => Some(*gen),
            _ => None,
        })
        .expect("island transition must emit ApplyIslandWindow")
}

fn drag_gen_from(effects: &[Effect]) -> u64 {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::ScheduleDragSnap { gen, .. } => Some(*gen),
            _ => None,
        })
        .expect("WindowMoved must schedule drag snap")
}

fn repaste_gen_from(effects: &[Effect]) -> u64 {
    effects
        .iter()
        .find_map(|effect| match effect {
            Effect::WaitRepasteFocusYield { gen, .. } => Some(*gen),
            _ => None,
        })
        .expect("repaste must wait for the focus-yield window")
}

fn wake(
    mode: AsrMode,
    health_ok: bool,
    managed_running: bool,
    session_current: bool,
    elapsed_ms: u64,
    timeout_ms: u64,
) -> WakeDecision {
    decide_engine_wake_step(WakeStepInput {
        mode,
        health_ok,
        managed_running,
        session_current,
        elapsed_ms,
        timeout_ms,
    })
}

// ---------------------------------------------------------------------------
// 1. PTT press & release before MicReady
// ---------------------------------------------------------------------------

#[test]
fn ptt_release_before_mic_ready_finishes_without_store() {
    let mut sm = AppStateMachine::new();
    let (session, start_effects) = start_ptt(&mut sm, 10);
    assert_eq!(sm.phase(), DictationPhase::Recording);
    assert_eq!(sm.island_mode(), IslandMode::Active);
    assert!(start_effects
        .iter()
        .any(|effect| matches!(effect, Effect::OpenMicrophone { session: s } if *s == session)));

    let release = handle(
        &mut sm,
        Event::HotkeyReleased {
            trigger_mode: TriggerMode::PushToTalk,
        },
    );
    assert!(
        release.is_empty(),
        "release before MicReady is a pending stop"
    );
    assert_eq!(sm.phase(), DictationPhase::Recording);

    let ready = handle(&mut sm, Event::MicReady { session });
    assert_eq!(
        ready,
        vec![Effect::FinishRecorder {
            session,
            duration_capped: false,
        }]
    );
    assert!(!has_store_recorder(&ready));
    assert_eq!(sm.phase(), DictationPhase::Transcribing);
    assert_eq!(sm.snapshot().state, "transcribing");
}

// ---------------------------------------------------------------------------
// 2. PTT after MicReady + Toggle semantics
// ---------------------------------------------------------------------------

#[test]
fn ptt_release_after_mic_ready_takes_and_finishes_recorder() {
    let mut sm = AppStateMachine::new();
    let (session, _) = start_ptt(&mut sm, 10);

    let ready = handle(&mut sm, Event::MicReady { session });
    assert_eq!(ready, vec![Effect::StoreRecorder]);
    assert_eq!(sm.phase(), DictationPhase::Recording);

    let toggle_release = handle(
        &mut sm,
        Event::HotkeyReleased {
            trigger_mode: TriggerMode::Toggle,
        },
    );
    assert!(
        toggle_release.is_empty(),
        "HotkeyReleased(Toggle) is a no-op while recording"
    );
    assert_eq!(sm.phase(), DictationPhase::Recording);

    let stop = handle(
        &mut sm,
        Event::HotkeyReleased {
            trigger_mode: TriggerMode::PushToTalk,
        },
    );
    assert_eq!(
        stop,
        vec![Effect::TakeAndFinishRecorder {
            session,
            duration_capped: false,
        }]
    );
    assert_eq!(sm.phase(), DictationPhase::Transcribing);
}

#[test]
fn toggle_hotkey_starts_stops_and_ignores_press_while_transcribing() {
    let mut sm = AppStateMachine::new();

    let start = handle(
        &mut sm,
        Event::HotkeyPressed {
            trigger_mode: TriggerMode::Toggle,
            now_ms: 10,
        },
    );
    let session = mic_session(&start);
    assert_eq!(sm.phase(), DictationPhase::Recording);

    let released = handle(
        &mut sm,
        Event::HotkeyReleased {
            trigger_mode: TriggerMode::Toggle,
        },
    );
    assert!(released.is_empty());
    assert_eq!(sm.phase(), DictationPhase::Recording);

    assert_eq!(
        handle(&mut sm, Event::MicReady { session }),
        vec![Effect::StoreRecorder]
    );

    let stop = handle(
        &mut sm,
        Event::HotkeyPressed {
            trigger_mode: TriggerMode::Toggle,
            now_ms: 40,
        },
    );
    assert_eq!(
        stop,
        vec![Effect::TakeAndFinishRecorder {
            session,
            duration_capped: false,
        }]
    );
    assert_eq!(sm.phase(), DictationPhase::Transcribing);

    let ignored = handle(
        &mut sm,
        Event::HotkeyPressed {
            trigger_mode: TriggerMode::Toggle,
            now_ms: 50,
        },
    );
    assert!(
        ignored.is_empty(),
        "Toggle press during Transcribing must be ignored"
    );
    assert_eq!(sm.phase(), DictationPhase::Transcribing);
    assert_eq!(sm.transcribe_gen(), session);
}

// ---------------------------------------------------------------------------
// 3. Cancel during mic-open
// ---------------------------------------------------------------------------

#[test]
fn cancel_during_mic_open_drops_late_ready_and_ignores_late_errors() {
    let mut sm = AppStateMachine::new();
    let (session, _) = start_ui(&mut sm, 10);
    assert_eq!(sm.phase(), DictationPhase::Recording);

    let cancelled = handle(&mut sm, Event::CancelRecording { now_ms: 20 });
    assert!(cancelled
        .iter()
        .any(|effect| matches!(effect, Effect::DropStoredRecorder)));
    assert_eq!(sm.phase(), DictationPhase::Idle);
    assert!(!sm.is_session_current(session));

    let late_ready = handle(&mut sm, Event::MicReady { session });
    assert_eq!(late_ready, vec![Effect::DropRecorder]);
    assert_eq!(sm.phase(), DictationPhase::Idle);

    let late_open_failed = handle(
        &mut sm,
        Event::MicOpenFailed {
            session,
            error: "late open".into(),
            now_ms: 30,
        },
    );
    assert!(late_open_failed.is_empty());

    let late_stream_error = handle(
        &mut sm,
        Event::MicStreamError {
            session,
            error: "late stream".into(),
            now_ms: 40,
        },
    );
    assert!(late_stream_error.is_empty());
    assert_eq!(sm.phase(), DictationPhase::Idle);
}

// ---------------------------------------------------------------------------
// 4. Cancel during lazy-wake & transcribing
// ---------------------------------------------------------------------------

#[test]
fn engine_wake_cancels_when_session_is_no_longer_current() {
    assert_eq!(
        wake(AsrMode::Managed, false, false, false, 0, 8_000),
        WakeDecision::Cancelled,
        "cancelled before spawn"
    );
    assert_eq!(
        wake(AsrMode::Managed, false, true, false, 120, 8_000),
        WakeDecision::Cancelled,
        "cancelled during poll"
    );
}

#[test]
fn stale_transcription_and_notices_are_dropped_after_cancel_or_newer_session() {
    let mut sm = AppStateMachine::new();
    let (session, _) = start_ui(&mut sm, 10);
    handle(&mut sm, Event::MicReady { session });
    handle(&mut sm, Event::StopRecording);
    assert_eq!(sm.phase(), DictationPhase::Transcribing);

    let notice = sm.set_transcribing_notice(session, "waking engine", 80);
    assert!(notice.is_some());
    assert_eq!(sm.snapshot().text, "waking engine");

    handle(&mut sm, Event::CancelRecording { now_ms: 30 });
    assert_eq!(sm.phase(), DictationPhase::Idle);

    assert!(sm
        .set_transcribing_notice(session, "late notice", 90)
        .is_none());
    assert!(finish_ok(&mut sm, session, 40).is_empty());
    assert!(handle(
        &mut sm,
        Event::TranscriptionFailed {
            session,
            error: "late fail".into(),
            duration_ms: 400,
            now_ms: 50,
        },
    )
    .is_empty());
    assert_eq!(sm.phase(), DictationPhase::Idle);

    let (newer, _) = start_ui(&mut sm, 60);
    handle(&mut sm, Event::MicReady { session: newer });
    handle(&mut sm, Event::StopRecording);
    assert_eq!(sm.phase(), DictationPhase::Transcribing);
    assert_ne!(newer, session);

    assert!(sm
        .set_transcribing_notice(session, "old session", 100)
        .is_none());
    assert!(finish_ok(&mut sm, session, 70).is_empty());
    assert!(handle(
        &mut sm,
        Event::TranscriptionFailed {
            session,
            error: "old fail".into(),
            duration_ms: 400,
            now_ms: 80,
        },
    )
    .is_empty());
    assert_eq!(sm.phase(), DictationPhase::Transcribing);
    assert!(sm
        .set_transcribing_notice(newer, "current notice", 110)
        .is_some());
}

#[test]
fn duplicate_transcription_finished_after_done_is_dropped() {
    let mut sm = AppStateMachine::new();
    let (session, _) = start_ui(&mut sm, 10);
    handle(&mut sm, Event::MicReady { session });
    handle(&mut sm, Event::StopRecording);

    let first = finish_ok(&mut sm, session, 40);
    assert_eq!(sm.phase(), DictationPhase::Done);
    assert_eq!(sm.island_mode(), IslandMode::Toast);
    assert!(first
        .iter()
        .any(|effect| matches!(effect, Effect::ScheduleReturnToIdle { delay_ms, .. } if *delay_ms == DONE_TOAST_DELAY_MS)));

    let duplicate = finish_ok(&mut sm, session, 50);
    assert!(duplicate.is_empty());
    assert_eq!(sm.phase(), DictationPhase::Done);
    assert_eq!(sm.snapshot().text, "hello");
}

// ---------------------------------------------------------------------------
// 5. MaxDurationReached races
// ---------------------------------------------------------------------------

#[test]
fn max_duration_after_mic_ready_takes_and_finishes_capped() {
    let mut sm = AppStateMachine::new();
    let (session, _) = start_ui(&mut sm, 10);
    handle(&mut sm, Event::MicReady { session });

    let capped = handle(&mut sm, Event::MaxDurationReached { session });
    assert_eq!(
        capped,
        vec![Effect::TakeAndFinishRecorder {
            session,
            duration_capped: true,
        }]
    );
    assert_eq!(sm.phase(), DictationPhase::Transcribing);
}

#[test]
fn max_duration_before_mic_ready_caps_pending_stop_then_finish_recorder() {
    let mut sm = AppStateMachine::new();
    let (session, _) = start_ui(&mut sm, 10);

    let pending = handle(&mut sm, Event::MaxDurationReached { session });
    assert!(
        pending.is_empty(),
        "max duration before MicReady only sets pending stop"
    );
    assert_eq!(sm.phase(), DictationPhase::Recording);

    let ready = handle(&mut sm, Event::MicReady { session });
    assert_eq!(
        ready,
        vec![Effect::FinishRecorder {
            session,
            duration_capped: true,
        }]
    );
    assert!(!has_store_recorder(&ready));
    assert_eq!(sm.phase(), DictationPhase::Transcribing);
}

#[test]
fn stale_max_duration_reached_is_ignored() {
    let mut sm = AppStateMachine::new();
    let (session, _) = start_ui(&mut sm, 10);
    handle(&mut sm, Event::CancelRecording { now_ms: 20 });

    let stale = handle(&mut sm, Event::MaxDurationReached { session });
    assert!(stale.is_empty());
    assert_eq!(sm.phase(), DictationPhase::Idle);

    let (current, _) = start_ui(&mut sm, 30);
    handle(&mut sm, Event::MicReady { session: current });
    let stale_again = handle(&mut sm, Event::MaxDurationReached { session });
    assert!(stale_again.is_empty());
    assert_eq!(sm.phase(), DictationPhase::Recording);
}

// ---------------------------------------------------------------------------
// 6. WindowBlur grace + suppression guards
// ---------------------------------------------------------------------------

#[test]
fn window_blur_respects_expand_grace_and_suppression_guards() {
    let mut sm = AppStateMachine::new();
    let t0 = 1_000;
    expand(&mut sm, t0);
    assert_eq!(sm.island_mode(), IslandMode::Expanded);

    let early = handle(
        &mut sm,
        Event::WindowBlur {
            now_ms: t0 + EXPAND_BLUR_GRACE_MS - 1,
        },
    );
    assert!(early.is_empty(), "blur at t0+249 must be ignored");
    assert_eq!(sm.island_mode(), IslandMode::Expanded);

    handle(&mut sm, Event::DialogOpenChanged { open: true });
    let dialog_blur = handle(
        &mut sm,
        Event::WindowBlur {
            now_ms: t0 + EXPAND_BLUR_GRACE_MS,
        },
    );
    assert!(
        dialog_blur.is_empty(),
        "blur is suppressed while dialog_open"
    );
    handle(&mut sm, Event::DialogOpenChanged { open: false });

    handle(&mut sm, Event::BeginSpeakerEnrollment);
    let enroll_blur = handle(
        &mut sm,
        Event::WindowBlur {
            now_ms: t0 + EXPAND_BLUR_GRACE_MS + 10,
        },
    );
    assert!(
        enroll_blur.is_empty(),
        "blur is suppressed while enrolling_speaker"
    );
    handle(&mut sm, Event::FinishSpeakerEnrollment);

    let collapse = handle(
        &mut sm,
        Event::WindowBlur {
            now_ms: t0 + EXPAND_BLUR_GRACE_MS,
        },
    );
    match last_apply(&collapse) {
        Effect::ApplyIslandWindow {
            target,
            focusable,
            deferred_collapse,
            ..
        } => {
            assert_eq!(*target, IslandMode::Idle);
            assert!(!*focusable);
            assert!(*deferred_collapse);
        }
        other => panic!("unexpected effect: {other:?}"),
    }
    assert!(collapse.iter().any(|effect| matches!(
        effect,
        Effect::ScheduleDeferredCollapse {
            delay_ms,
            ..
        } if *delay_ms == COLLAPSE_SHRINK_DELAY_MS
    )));
    assert_eq!(sm.island_mode(), IslandMode::Idle);
}

// ---------------------------------------------------------------------------
// 7. Deferred collapse raced by new recording or re-expand
// ---------------------------------------------------------------------------

#[test]
fn deferred_collapse_is_dropped_when_raced_by_recording_or_reexpand() {
    let mut sm = AppStateMachine::new();
    expand(&mut sm, 1_000);
    let blur = handle(&mut sm, Event::WindowBlur { now_ms: 1_300 });
    let g1 = island_gen_from(&blur);
    assert!(blur.iter().any(|effect| matches!(
        effect,
        Effect::ScheduleDeferredCollapse { gen, delay_ms }
            if *gen == g1 && *delay_ms == COLLAPSE_SHRINK_DELAY_MS
    )));

    let started = handle(
        &mut sm,
        Event::StartRecording {
            from_ui: false,
            now_ms: 1_310,
        },
    );
    let g2 = island_gen_from(&started);
    assert_ne!(g1, g2);
    match last_apply(&started) {
        Effect::ApplyIslandWindow {
            target, focusable, ..
        } => {
            assert_eq!(*target, IslandMode::Active);
            assert!(!*focusable);
        }
        other => panic!("unexpected effect: {other:?}"),
    }
    assert_eq!(sm.island_mode(), IslandMode::Active);

    let raced = handle(&mut sm, Event::DeferredCollapseElapsed { gen: g1 });
    assert!(
        raced.is_empty(),
        "stale deferred collapse after StartRecording must be dropped"
    );

    let mut sm = AppStateMachine::new();
    expand(&mut sm, 2_000);
    let blur = handle(&mut sm, Event::WindowBlur { now_ms: 2_300 });
    let g1 = island_gen_from(&blur);

    let reexpand = expand(&mut sm, 2_310);
    let g2 = island_gen_from(&reexpand);
    assert_ne!(g1, g2);
    match last_apply(&reexpand) {
        Effect::ApplyIslandWindow {
            target, focusable, ..
        } => {
            assert_eq!(*target, IslandMode::Expanded);
            assert!(*focusable);
        }
        other => panic!("unexpected effect: {other:?}"),
    }

    let raced = handle(&mut sm, Event::DeferredCollapseElapsed { gen: g1 });
    assert!(
        raced.is_empty(),
        "stale deferred collapse after re-expand must be dropped"
    );
    assert_eq!(sm.island_mode(), IslandMode::Expanded);
}

#[test]
fn unraced_deferred_collapse_completes_idle_and_non_focusable() {
    let mut sm = AppStateMachine::new();
    expand(&mut sm, 1_000);
    let blur = handle(&mut sm, Event::WindowBlur { now_ms: 1_300 });
    let g1 = island_gen_from(&blur);

    let complete = handle(&mut sm, Event::DeferredCollapseElapsed { gen: g1 });
    assert_eq!(
        complete,
        vec![Effect::CompleteDeferredCollapse {
            gen: g1,
            mode: IslandMode::Idle,
            focusable: false,
        }]
    );
}

// ---------------------------------------------------------------------------
// 8. Focus-return invariant sweep
// ---------------------------------------------------------------------------

#[test]
fn focus_return_invariant_holds_across_interleaved_island_lifecycle() {
    let mut sm = AppStateMachine::new();
    let mut seen_apply = 0usize;
    let mut seen_complete = 0usize;
    let mut drive = |sm: &mut AppStateMachine, event: Event| {
        let effects = handle(sm, event);
        for effect in &effects {
            match effect {
                Effect::ApplyIslandWindow { .. } => seen_apply += 1,
                Effect::CompleteDeferredCollapse { .. } => seen_complete += 1,
                _ => {}
            }
        }
        effects
    };

    drive(&mut sm, Event::TrayToggleIsland { now_ms: 100 });
    assert_eq!(sm.island_mode(), IslandMode::Expanded);

    drive(&mut sm, Event::DockChanged { now_ms: 110 });
    assert_eq!(sm.island_mode(), IslandMode::Expanded);

    let blur = drive(&mut sm, Event::WindowBlur { now_ms: 400 });
    let collapse_gen = island_gen_from(&blur);
    drive(
        &mut sm,
        Event::DeferredCollapseElapsed { gen: collapse_gen },
    );
    assert_eq!(sm.island_mode(), IslandMode::Idle);

    drive(
        &mut sm,
        Event::StartRecording {
            from_ui: false,
            now_ms: 500,
        },
    );
    assert_eq!(sm.island_mode(), IslandMode::Active);
    drive(&mut sm, Event::CancelRecording { now_ms: 520 });
    assert_eq!(sm.island_mode(), IslandMode::Idle);

    let start = drive(
        &mut sm,
        Event::StartRecording {
            from_ui: true,
            now_ms: 600,
        },
    );
    let session = mic_session(&start);
    drive(&mut sm, Event::MicReady { session });
    drive(&mut sm, Event::StopRecording);
    let done = drive(
        &mut sm,
        Event::TranscriptionFinished {
            session,
            text: "toast".into(),
            duration_ms: 200,
            pasted: true,
            paste_notice: None,
            now_ms: 700,
        },
    );
    assert_eq!(sm.island_mode(), IslandMode::Toast);
    let hide_gen = hide_gen_from(&done);

    drive(&mut sm, Event::TrayToggleIsland { now_ms: 720 });
    assert_eq!(sm.island_mode(), IslandMode::Expanded);
    drive(
        &mut sm,
        Event::ReturnToIdleElapsed {
            gen: hide_gen,
            now_ms: 2_300,
        },
    );
    assert_eq!(sm.phase(), DictationPhase::Idle);
    assert_eq!(sm.island_mode(), IslandMode::Expanded);

    drive(&mut sm, Event::WindowCloseRequested { now_ms: 2_400 });
    assert_eq!(sm.island_mode(), IslandMode::Idle);

    drive(&mut sm, Event::TrayToggleIsland { now_ms: 2_500 });
    drive(&mut sm, Event::DockChanged { now_ms: 2_510 });
    drive(
        &mut sm,
        Event::StartRecording {
            from_ui: false,
            now_ms: 2_600,
        },
    );
    drive(&mut sm, Event::CancelRecording { now_ms: 2_620 });
    drive(&mut sm, Event::TrayToggleIsland { now_ms: 2_700 });
    drive(&mut sm, Event::WindowCloseRequested { now_ms: 2_800 });

    assert!(seen_apply > 0, "sweep must emit ApplyIslandWindow");
    assert!(
        seen_complete > 0,
        "sweep must emit CompleteDeferredCollapse"
    );
}

// ---------------------------------------------------------------------------
// 9. Drag-snap debounce & placing guard
// ---------------------------------------------------------------------------

#[test]
fn drag_snap_debounce_coalesces_and_respects_placing_and_mode_guards() {
    let mut sm = AppStateMachine::new();

    handle(&mut sm, Event::WindowPlacingChanged { placing: true });
    assert!(sm.is_island_placing());
    assert!(
        handle(&mut sm, Event::WindowMoved).is_empty(),
        "WindowMoved is ignored while placing"
    );
    handle(&mut sm, Event::WindowPlacingChanged { placing: false });

    expand(&mut sm, 100);
    assert!(
        handle(&mut sm, Event::WindowMoved).is_empty(),
        "WindowMoved is ignored outside Idle"
    );
    handle(
        &mut sm,
        Event::SetIslandMode {
            target: IslandMode::Idle,
            immediate_shrink: true,
            now_ms: 120,
        },
    );

    let first = handle(&mut sm, Event::WindowMoved);
    let g1 = drag_gen_from(&first);
    assert!(first.iter().any(|effect| matches!(
        effect,
        Effect::ScheduleDragSnap { gen, delay_ms }
            if *gen == g1 && *delay_ms == DRAG_SNAP_DEBOUNCE_MS
    )));

    let second = handle(&mut sm, Event::WindowMoved);
    let g2 = drag_gen_from(&second);
    assert_ne!(g1, g2);

    let third = handle(&mut sm, Event::WindowMoved);
    let g3 = drag_gen_from(&third);
    assert_ne!(g2, g3);

    assert!(handle(&mut sm, Event::DragSnapElapsed { gen: g1 }).is_empty());
    assert!(handle(&mut sm, Event::DragSnapElapsed { gen: g2 }).is_empty());
    assert_eq!(
        handle(&mut sm, Event::DragSnapElapsed { gen: g3 }),
        vec![Effect::SnapIslandDock]
    );

    let pending = handle(&mut sm, Event::WindowMoved);
    let pending_gen = drag_gen_from(&pending);
    handle(&mut sm, Event::WindowPlacingChanged { placing: true });
    assert!(
        handle(&mut sm, Event::DragSnapElapsed { gen: pending_gen }).is_empty(),
        "placing:true cancels pending DragSnapElapsed"
    );
    handle(&mut sm, Event::WindowPlacingChanged { placing: false });

    let pending = handle(&mut sm, Event::WindowMoved);
    let pending_gen = drag_gen_from(&pending);
    handle(
        &mut sm,
        Event::StartRecording {
            from_ui: false,
            now_ms: 200,
        },
    );
    assert_ne!(sm.island_mode(), IslandMode::Idle);
    assert!(
        handle(&mut sm, Event::DragSnapElapsed { gen: pending_gen }).is_empty(),
        "leaving Idle cancels pending DragSnapElapsed"
    );
}

// ---------------------------------------------------------------------------
// 10. Recording raced by speaker enrollment & history re-paste
// ---------------------------------------------------------------------------

#[test]
fn enrollment_and_repaste_are_mutually_exclusive_with_dictation() {
    let mut sm = AppStateMachine::new();

    assert_eq!(
        handle(&mut sm, Event::BeginSpeakerEnrollment),
        vec![Effect::EnrollmentStarted]
    );
    assert!(sm.is_enrolling_speaker());
    assert_eq!(
        handle(&mut sm, Event::BeginSpeakerEnrollment),
        vec![Effect::EnrollmentRejected(
            EnrollmentBusyReason::AlreadyEnrolling
        )]
    );
    assert!(
        handle(
            &mut sm,
            Event::StartRecording {
                from_ui: false,
                now_ms: 10,
            },
        )
        .is_empty(),
        "active enrollment blocks StartRecording"
    );
    assert_eq!(sm.phase(), DictationPhase::Idle);
    handle(&mut sm, Event::FinishSpeakerEnrollment);

    let (session, _) = start_ui(&mut sm, 20);
    assert_eq!(
        handle(&mut sm, Event::BeginSpeakerEnrollment),
        vec![Effect::EnrollmentRejected(
            EnrollmentBusyReason::DictationActive
        )]
    );
    assert!(handle(&mut sm, Event::TrayToggleIsland { now_ms: 30 }).is_empty());
    assert_eq!(
        handle(
            &mut sm,
            Event::BeginRepaste {
                text_empty: false,
                now_ms: 40,
            },
        ),
        vec![Effect::RepasteRejectedBusy]
    );

    handle(&mut sm, Event::MicReady { session });
    handle(&mut sm, Event::StopRecording);
    assert_eq!(sm.phase(), DictationPhase::Transcribing);
    assert_eq!(
        handle(&mut sm, Event::BeginSpeakerEnrollment),
        vec![Effect::EnrollmentRejected(
            EnrollmentBusyReason::DictationActive
        )]
    );
    assert!(handle(&mut sm, Event::TrayToggleIsland { now_ms: 50 }).is_empty());
    assert_eq!(
        handle(
            &mut sm,
            Event::BeginRepaste {
                text_empty: false,
                now_ms: 60,
            },
        ),
        vec![Effect::RepasteRejectedBusy]
    );
}

#[test]
fn empty_repaste_is_skipped_and_unraced_repaste_completes_cleanly() {
    let mut sm = AppStateMachine::new();
    assert_eq!(
        handle(
            &mut sm,
            Event::BeginRepaste {
                text_empty: true,
                now_ms: 10,
            },
        ),
        vec![Effect::RepasteSkippedEmpty]
    );

    expand(&mut sm, 20);
    let begin = handle(
        &mut sm,
        Event::BeginRepaste {
            text_empty: false,
            now_ms: 30,
        },
    );
    match last_apply(&begin) {
        Effect::ApplyIslandWindow {
            target, focusable, ..
        } => {
            assert_eq!(*target, IslandMode::Idle);
            assert!(!*focusable);
        }
        other => panic!("unexpected effect: {other:?}"),
    }
    let gen = repaste_gen_from(&begin);
    assert!(begin.iter().any(|effect| matches!(
        effect,
        Effect::WaitRepasteFocusYield { gen: g, delay_ms }
            if *g == gen && *delay_ms == REPASTE_FOCUS_YIELD_MS
    )));

    assert_eq!(
        handle(&mut sm, Event::RepasteFocusYieldElapsed { gen }),
        vec![Effect::ExecuteRepaste { gen }]
    );

    let completed = handle(
        &mut sm,
        Event::RepasteCompleted {
            gen,
            text: "history line".into(),
            pasted: true,
            notice: None,
            now_ms: 160,
        },
    );
    assert_eq!(sm.phase(), DictationPhase::Done);
    assert_eq!(sm.island_mode(), IslandMode::Toast);
    assert!(completed.iter().any(|effect| matches!(
        effect,
        Effect::ScheduleReturnToIdle { delay_ms, .. } if *delay_ms == DONE_TOAST_DELAY_MS
    )));
}

#[test]
fn repaste_focus_yield_aborts_when_raced_by_dictation() {
    let mut sm = AppStateMachine::new();
    let begin = handle(
        &mut sm,
        Event::BeginRepaste {
            text_empty: false,
            now_ms: 10,
        },
    );
    let r1 = repaste_gen_from(&begin);

    handle(
        &mut sm,
        Event::StartRecording {
            from_ui: false,
            now_ms: 20,
        },
    );
    assert_eq!(sm.phase(), DictationPhase::Recording);
    handle(&mut sm, Event::CancelRecording { now_ms: 30 });
    assert_eq!(sm.phase(), DictationPhase::Idle);

    assert_eq!(
        handle(&mut sm, Event::RepasteFocusYieldElapsed { gen: r1 }),
        vec![Effect::RepasteAbortedBusy]
    );
    assert!(handle(
        &mut sm,
        Event::RepasteCompleted {
            gen: r1,
            text: "late".into(),
            pasted: true,
            notice: None,
            now_ms: 140,
        },
    )
    .is_empty());
    assert_eq!(sm.phase(), DictationPhase::Idle);
}

// ---------------------------------------------------------------------------
// 11. Toast ReturnToIdleElapsed raced by new dictation
// ---------------------------------------------------------------------------

#[test]
fn return_to_idle_elapsed_is_ignored_after_new_dictation_bumps_hide_gen() {
    let mut sm = AppStateMachine::new();
    let (session, _) = start_ui(&mut sm, 10);
    handle(&mut sm, Event::MicReady { session });
    handle(&mut sm, Event::StopRecording);
    let done = finish_ok(&mut sm, session, 40);
    let h1 = hide_gen_from(&done);
    assert!(done.iter().any(|effect| matches!(
        effect,
        Effect::ScheduleReturnToIdle { gen, delay_ms }
            if *gen == h1 && *delay_ms == DONE_TOAST_DELAY_MS
    )));

    start_ui(&mut sm, 50);
    assert_ne!(sm.hide_gen(), h1);
    assert!(handle(
        &mut sm,
        Event::ReturnToIdleElapsed {
            gen: h1,
            now_ms: 1_600,
        },
    )
    .is_empty());

    handle(&mut sm, Event::CancelRecording { now_ms: 60 });
    assert!(
        handle(
            &mut sm,
            Event::ReturnToIdleElapsed {
                gen: h1,
                now_ms: 1_700,
            },
        )
        .is_empty(),
        "stale hide timer stays dropped after the raced dictation cancels"
    );

    let (again, _) = start_ui(&mut sm, 70);
    handle(&mut sm, Event::MicReady { session: again });
    handle(&mut sm, Event::StopRecording);
    finish_ok(&mut sm, again, 90);
    assert!(
        handle(
            &mut sm,
            Event::ReturnToIdleElapsed {
                gen: h1,
                now_ms: 1_800,
            },
        )
        .is_empty(),
        "stale hide timer stays dropped after the raced dictation finishes"
    );
}

#[test]
fn return_to_idle_elapsed_resets_phase_without_collapsing_expanded_drawer() {
    let mut sm = AppStateMachine::new();
    let (session, _) = start_ui(&mut sm, 10);
    handle(&mut sm, Event::MicReady { session });
    handle(&mut sm, Event::StopRecording);
    let done = finish_ok(&mut sm, session, 40);
    let hide_gen = hide_gen_from(&done);

    handle(&mut sm, Event::TrayToggleIsland { now_ms: 50 });
    assert_eq!(sm.island_mode(), IslandMode::Expanded);
    assert_eq!(sm.phase(), DictationPhase::Done);

    let elapsed = handle(
        &mut sm,
        Event::ReturnToIdleElapsed {
            gen: hide_gen,
            now_ms: 1_600,
        },
    );
    assert_eq!(sm.phase(), DictationPhase::Idle);
    assert_eq!(sm.island_mode(), IslandMode::Expanded);
    assert!(
        !elapsed
            .iter()
            .any(|effect| matches!(effect, Effect::ApplyIslandWindow { .. })),
        "ReturnToIdleElapsed must not collapse an Expanded drawer"
    );

    let mut sm = AppStateMachine::new();
    let (session, _) = start_ui(&mut sm, 10);
    handle(&mut sm, Event::MicReady { session });
    handle(&mut sm, Event::StopRecording);
    let failed = handle(
        &mut sm,
        Event::TranscriptionFailed {
            session,
            error: "engine down".into(),
            duration_ms: 200,
            now_ms: 40,
        },
    );
    let hide_gen = hide_gen_from(&failed);
    handle(&mut sm, Event::TrayToggleIsland { now_ms: 50 });
    handle(
        &mut sm,
        Event::ReturnToIdleElapsed {
            gen: hide_gen,
            now_ms: 2_700,
        },
    );
    assert_eq!(sm.phase(), DictationPhase::Idle);
    assert_eq!(sm.island_mode(), IslandMode::Expanded);
}

// ---------------------------------------------------------------------------
// 12. Focus-return & clipboard restore planners
// ---------------------------------------------------------------------------

#[test]
fn dictation_and_repaste_planners_cover_hotkey_ui_empty_and_clamp() {
    let hotkey = plan_dictation_paste(true, "hello", false, true, 400);
    assert!(hotkey.should_paste);
    assert!(hotkey.simulate_keys);
    assert!(hotkey.restore_clipboard);
    assert_eq!(hotkey.restore_delay_ms, 400);

    let ui = plan_dictation_paste(true, "hello", true, false, 400);
    assert!(ui.should_paste);
    assert!(!ui.simulate_keys);
    assert!(!ui.restore_clipboard);

    let no_auto = plan_dictation_paste(false, "hello", false, true, 400);
    assert!(!no_auto.should_paste);
    assert!(no_auto.simulate_keys);

    let empty = plan_dictation_paste(true, "", false, true, 400);
    assert!(!empty.should_paste);

    assert_eq!(
        plan_dictation_paste(true, "hello", false, true, 10).restore_delay_ms,
        50
    );
    assert_eq!(
        plan_dictation_paste(true, "hello", false, true, 50).restore_delay_ms,
        50
    );
    assert_eq!(
        plan_dictation_paste(true, "hello", false, true, 2_000).restore_delay_ms,
        2_000
    );
    assert_eq!(
        plan_dictation_paste(true, "hello", false, true, 9_999).restore_delay_ms,
        2_000
    );

    let repaste = plan_repaste(true, 10);
    assert!(repaste.should_paste);
    assert!(repaste.simulate_keys);
    assert!(repaste.restore_clipboard);
    assert_eq!(repaste.restore_delay_ms, 50);
    assert_eq!(plan_repaste(false, 9_999).restore_delay_ms, 2_000);
    assert!(!plan_repaste(false, 400).restore_clipboard);
}

#[test]
fn clipboard_restore_requires_simulated_paste_success_and_backup() {
    for backup in [
        ClipboardBackupKind::None,
        ClipboardBackupKind::Text,
        ClipboardBackupKind::Image,
    ] {
        assert!(!should_restore_clipboard(backup, false, true, true));
        assert!(!should_restore_clipboard(backup, true, false, true));
        assert!(!should_restore_clipboard(backup, true, true, false));
    }

    assert!(!should_restore_clipboard(
        ClipboardBackupKind::None,
        true,
        true,
        true
    ));
    assert!(should_restore_clipboard(
        ClipboardBackupKind::Text,
        true,
        true,
        true
    ));
    assert!(should_restore_clipboard(
        ClipboardBackupKind::Image,
        true,
        true,
        true
    ));
}

// ---------------------------------------------------------------------------
// 13. Engine lazy-wake, shared-instance coexistence & hot-switch fallback
// ---------------------------------------------------------------------------

#[test]
fn engine_wake_shared_instance_and_managed_poll_paths() {
    assert_eq!(
        wake(AsrMode::External, true, false, true, 0, 8_000),
        WakeDecision::Ready,
        "healthy shared instance is reused"
    );
    assert_eq!(
        wake(AsrMode::Managed, true, false, true, 0, 8_000),
        WakeDecision::Ready
    );
    assert_eq!(
        wake(AsrMode::External, false, false, true, 0, 8_000),
        WakeDecision::FailExternalUnreachable
    );

    assert_eq!(
        wake(AsrMode::Managed, false, false, true, 0, 8_000),
        WakeDecision::SpawnManagedThenPoll
    );
    assert_eq!(
        wake(AsrMode::Managed, false, true, true, 100, 8_000),
        WakeDecision::PollWait
    );
    assert_eq!(
        wake(AsrMode::Managed, true, true, true, 200, 8_000),
        WakeDecision::Ready
    );
    assert_eq!(
        wake(AsrMode::Managed, false, true, true, 8_000, 8_000),
        WakeDecision::FailTimeout
    );
    assert_eq!(
        wake(AsrMode::Managed, false, true, false, 200, 8_000),
        WakeDecision::Cancelled
    );
}

#[test]
fn engine_ownership_toggle_and_exit_never_kill_shared_external() {
    assert_eq!(
        EngineOwnership::classify(true, false),
        EngineOwnership::ManagedBySelf
    );
    assert_eq!(
        EngineOwnership::classify(true, true),
        EngineOwnership::ManagedBySelf
    );
    assert_eq!(
        EngineOwnership::classify(false, true),
        EngineOwnership::SharedExternal
    );
    assert_eq!(
        EngineOwnership::classify(false, false),
        EngineOwnership::Stopped
    );

    assert_eq!(
        decide_engine_toggle(EngineOwnership::SharedExternal),
        EngineToggleAction::ReuseSharedHealthy
    );
    assert_eq!(
        decide_engine_toggle(EngineOwnership::ManagedBySelf),
        EngineToggleAction::StopManagedChild
    );
    assert_eq!(
        decide_engine_toggle(EngineOwnership::Stopped),
        EngineToggleAction::StartManagedChild
    );

    assert!(!should_shutdown_on_exit(EngineOwnership::SharedExternal));
    assert!(!should_shutdown_on_exit(EngineOwnership::Stopped));
    assert!(should_shutdown_on_exit(EngineOwnership::ManagedBySelf));
}

#[test]
fn model_switch_planner_covers_inplace_restart_and_shared_fallback() {
    for mode in [AsrMode::Managed, AsrMode::External] {
        for managed_by_self in [true, false] {
            assert_eq!(
                decide_model_switch(mode, SwitchProbe::Switched, managed_by_self),
                SwitchAction::CompleteInPlaceSwitch
            );
        }
    }

    assert_eq!(
        decide_model_switch(AsrMode::Managed, SwitchProbe::Unsupported, true),
        SwitchAction::RestartManaged {
            shutdown_managed_child: true,
        }
    );
    assert_eq!(
        decide_model_switch(AsrMode::Managed, SwitchProbe::Unsupported, false),
        SwitchAction::FailUnsupported,
        "shared external instance must not be restarted"
    );
    assert_eq!(
        decide_model_switch(AsrMode::External, SwitchProbe::Unsupported, false),
        SwitchAction::FailUnsupported
    );
    assert_eq!(
        decide_model_switch(AsrMode::External, SwitchProbe::Unsupported, true),
        SwitchAction::FailUnsupported
    );

    assert_eq!(
        decide_model_switch(AsrMode::Managed, SwitchProbe::Unhealthy, true),
        SwitchAction::RestartManaged {
            shutdown_managed_child: true,
        }
    );
    assert_eq!(
        decide_model_switch(AsrMode::Managed, SwitchProbe::Unhealthy, false),
        SwitchAction::RestartManaged {
            shutdown_managed_child: false,
        }
    );
    assert_eq!(
        decide_model_switch(AsrMode::External, SwitchProbe::Unhealthy, false),
        SwitchAction::FailExternalUnreachablePersistPath
    );
}
