use serde::{Deserialize, Serialize};

pub const EXPAND_BLUR_GRACE_MS: u64 = 250;
pub const COLLAPSE_SHRINK_DELAY_MS: u64 = 200;
pub const DRAG_SNAP_DEBOUNCE_MS: u64 = 260;
pub const DONE_TOAST_DELAY_MS: u64 = 1500;
pub const ERROR_TOAST_DELAY_MS: u64 = 2600;
pub const REPASTE_FOCUS_YIELD_MS: u64 = 120;
pub const EXPANDED_CONTEXT_DELAY_MS: u64 = 160;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum IslandMode {
    Idle,
    Active,
    Toast,
    Expanded,
}

impl IslandMode {
    pub fn parse(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "idle" => Some(Self::Idle),
            "active" => Some(Self::Active),
            "toast" => Some(Self::Toast),
            "expanded" => Some(Self::Expanded),
            _ => None,
        }
    }

    pub fn window_size(self) -> (f64, f64) {
        match self {
            Self::Idle => (180.0, 56.0),
            Self::Active | Self::Toast => (344.0, 76.0),
            Self::Expanded => (404.0, 468.0),
        }
    }

    /// Invariant: the Dynamic Island window is strictly non-focusable outside `Expanded`
    /// so active dictation and passive toasts never steal foreground cursor focus.
    pub fn is_focusable(self) -> bool {
        self == Self::Expanded
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DictationPhase {
    Idle,
    Recording,
    Transcribing,
    Done,
    Error,
}

impl DictationPhase {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Recording => "recording",
            Self::Transcribing => "transcribing",
            Self::Done => "done",
            Self::Error => "error",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Recording | Self::Transcribing)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TriggerMode {
    Toggle,
    PushToTalk,
}

impl TriggerMode {
    pub fn parse(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("push_to_talk") {
            Self::PushToTalk
        } else {
            Self::Toggle
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnrollmentBusyReason {
    DictationActive,
    AlreadyEnrolling,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct StateSnapshot {
    pub state: String,
    pub text: String,
    pub error: Option<String>,
    pub elapsed_ms: u64,
    pub pasted: bool,
}

impl StateSnapshot {
    pub fn idle() -> Self {
        Self::new(DictationPhase::Idle, "", None, 0, false)
    }

    pub fn new(
        phase: DictationPhase,
        text: impl Into<String>,
        error: Option<String>,
        elapsed_ms: u64,
        pasted: bool,
    ) -> Self {
        Self {
            state: phase.as_str().to_string(),
            text: text.into(),
            error,
            elapsed_ms,
            pasted,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Event {
    // Dynamic Island & window lifecycle
    SetIslandMode {
        target: IslandMode,
        immediate_shrink: bool,
        now_ms: u64,
    },
    DeferredCollapseElapsed {
        gen: u64,
    },
    WindowBlur {
        now_ms: u64,
    },
    WindowCloseRequested {
        now_ms: u64,
    },
    WindowMoved,
    DragSnapElapsed {
        gen: u64,
    },
    WindowPlacingChanged {
        placing: bool,
    },
    DialogOpenChanged {
        open: bool,
    },
    TrayToggleIsland {
        now_ms: u64,
    },
    DockChanged {
        now_ms: u64,
    },

    // Dictation & hotkey lifecycle
    HotkeyPressed {
        trigger_mode: TriggerMode,
        now_ms: u64,
    },
    HotkeyReleased {
        trigger_mode: TriggerMode,
    },
    StartRecording {
        from_ui: bool,
        now_ms: u64,
    },
    ToggleRecording {
        from_ui: bool,
        now_ms: u64,
    },
    StopRecording,
    CancelRecording {
        now_ms: u64,
    },
    MicReady {
        session: u64,
    },
    MicOpenFailed {
        session: u64,
        error: String,
        now_ms: u64,
    },
    MicStreamError {
        session: u64,
        error: String,
        now_ms: u64,
    },
    MaxDurationReached {
        session: u64,
    },
    TranscriptionFinished {
        session: u64,
        text: String,
        duration_ms: u64,
        pasted: bool,
        paste_notice: Option<String>,
        now_ms: u64,
    },
    TranscriptionFailed {
        session: u64,
        error: String,
        duration_ms: u64,
        now_ms: u64,
    },
    ReturnToIdleElapsed {
        gen: u64,
        now_ms: u64,
    },
    AppExit,

    // Speaker enrollment mutual exclusion
    BeginSpeakerEnrollment,
    FinishSpeakerEnrollment,

    // History re-paste focus-yield lifecycle
    BeginRepaste {
        text_empty: bool,
        now_ms: u64,
    },
    RepasteFocusYieldElapsed {
        gen: u64,
    },
    RepasteCompleted {
        gen: u64,
        text: String,
        pasted: bool,
        notice: Option<String>,
        now_ms: u64,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    ApplyIslandWindow {
        gen: u64,
        target: IslandMode,
        was_expanded: bool,
        focusable: bool,
        deferred_collapse: bool,
    },
    EmitIslandLayout {
        mode: IslandMode,
    },
    ScheduleDeferredCollapse {
        gen: u64,
        delay_ms: u64,
    },
    CompleteDeferredCollapse {
        gen: u64,
        mode: IslandMode,
        focusable: bool,
    },
    ScheduleDragSnap {
        gen: u64,
        delay_ms: u64,
    },
    SnapIslandDock,
    EmitState(StateSnapshot),
    CaptureForegroundContext {
        session: u64,
        delay_ms: Option<u64>,
    },
    StartElapsedTicker {
        session: u64,
    },
    StartMaxDurationWatch {
        session: u64,
    },
    OpenMicrophone {
        session: u64,
    },
    StoreRecorder,
    DropRecorder,
    DropStoredRecorder,
    FinishRecorder {
        session: u64,
        duration_capped: bool,
    },
    TakeAndFinishRecorder {
        session: u64,
        duration_capped: bool,
    },
    ScheduleReturnToIdle {
        gen: u64,
        delay_ms: u64,
    },
    EnrollmentStarted,
    EnrollmentRejected(EnrollmentBusyReason),
    RepasteSkippedEmpty,
    RepasteRejectedBusy,
    WaitRepasteFocusYield {
        gen: u64,
        delay_ms: u64,
    },
    ExecuteRepaste {
        gen: u64,
    },
    RepasteAbortedBusy,
}

#[derive(Debug, Clone)]
pub struct AppStateMachine {
    phase: DictationPhase,
    snapshot: StateSnapshot,
    island_mode: IslandMode,
    expanded_at_ms: Option<u64>,
    island_gen: u64,
    hide_gen: u64,
    drag_snap_gen: u64,
    transcribe_gen: u64,
    repaste_gen: u64,
    mic_ready: bool,
    pending_stop: bool,
    from_ui: bool,
    duration_capped: bool,
    island_placing: bool,
    dialog_open: bool,
    enrolling_speaker: bool,
}

impl Default for AppStateMachine {
    fn default() -> Self {
        Self::new()
    }
}

impl AppStateMachine {
    pub fn new() -> Self {
        Self {
            phase: DictationPhase::Idle,
            snapshot: StateSnapshot::idle(),
            island_mode: IslandMode::Idle,
            expanded_at_ms: None,
            island_gen: 0,
            hide_gen: 0,
            drag_snap_gen: 0,
            transcribe_gen: 0,
            repaste_gen: 0,
            mic_ready: false,
            pending_stop: false,
            from_ui: false,
            duration_capped: false,
            island_placing: false,
            dialog_open: false,
            enrolling_speaker: false,
        }
    }

    pub fn phase(&self) -> DictationPhase {
        self.phase
    }

    pub fn island_mode(&self) -> IslandMode {
        self.island_mode
    }

    pub fn snapshot(&self) -> &StateSnapshot {
        &self.snapshot
    }

    pub fn is_session_current(&self, session: u64) -> bool {
        self.transcribe_gen == session
    }

    pub fn from_ui(&self) -> bool {
        self.from_ui
    }

    pub fn is_enrolling_speaker(&self) -> bool {
        self.enrolling_speaker
    }

    pub fn is_dialog_open(&self) -> bool {
        self.dialog_open
    }

    pub fn is_island_placing(&self) -> bool {
        self.island_placing
    }

    pub fn island_gen(&self) -> u64 {
        self.island_gen
    }

    pub fn hide_gen(&self) -> u64 {
        self.hide_gen
    }

    pub fn drag_snap_gen(&self) -> u64 {
        self.drag_snap_gen
    }

    pub fn transcribe_gen(&self) -> u64 {
        self.transcribe_gen
    }

    pub fn repaste_gen(&self) -> u64 {
        self.repaste_gen
    }

    /// Updates the in-flight transcribing notice text (e.g. max-duration notice or
    /// lazy-wake progress) ONLY if `session` is still current and phase is `Transcribing`.
    pub fn set_transcribing_notice(
        &mut self,
        session: u64,
        text: impl Into<String>,
        elapsed_ms: u64,
    ) -> Option<StateSnapshot> {
        if self.transcribe_gen != session || self.phase != DictationPhase::Transcribing {
            return None;
        }
        let snap = StateSnapshot::new(DictationPhase::Transcribing, text, None, elapsed_ms, false);
        self.snapshot = snap.clone();
        Some(snap)
    }

    pub fn handle(&mut self, event: Event) -> Vec<Effect> {
        match event {
            Event::SetIslandMode {
                target,
                immediate_shrink,
                now_ms,
            } => {
                let mut effects = Vec::new();
                self.transition_island(target, immediate_shrink, now_ms, &mut effects);
                effects
            }
            Event::DeferredCollapseElapsed { gen } => {
                if self.island_gen != gen {
                    return Vec::new();
                }
                vec![Effect::CompleteDeferredCollapse {
                    gen,
                    mode: self.island_mode,
                    focusable: self.island_mode.is_focusable(),
                }]
            }
            Event::WindowBlur { now_ms } => {
                if self.should_collapse_on_blur(now_ms) {
                    let mut effects = Vec::new();
                    self.transition_island(IslandMode::Idle, false, now_ms, &mut effects);
                    effects
                } else {
                    Vec::new()
                }
            }
            Event::WindowCloseRequested { now_ms } => {
                let mut effects = Vec::new();
                self.transition_island(IslandMode::Idle, true, now_ms, &mut effects);
                effects
            }
            Event::WindowMoved => {
                if self.island_placing || self.island_mode != IslandMode::Idle {
                    return Vec::new();
                }
                self.drag_snap_gen = self.drag_snap_gen.wrapping_add(1);
                vec![Effect::ScheduleDragSnap {
                    gen: self.drag_snap_gen,
                    delay_ms: DRAG_SNAP_DEBOUNCE_MS,
                }]
            }
            Event::DragSnapElapsed { gen } => {
                if self.drag_snap_gen != gen || self.island_mode != IslandMode::Idle {
                    return Vec::new();
                }
                vec![Effect::SnapIslandDock]
            }
            Event::WindowPlacingChanged { placing } => {
                self.island_placing = placing;
                if placing {
                    self.drag_snap_gen = self.drag_snap_gen.wrapping_add(1);
                }
                Vec::new()
            }
            Event::DialogOpenChanged { open } => {
                self.dialog_open = open;
                Vec::new()
            }
            Event::TrayToggleIsland { now_ms } => {
                if self.phase.is_active() {
                    return Vec::new();
                }
                let target = if self.island_mode == IslandMode::Expanded {
                    IslandMode::Idle
                } else {
                    IslandMode::Expanded
                };
                let mut effects = Vec::new();
                self.transition_island(target, true, now_ms, &mut effects);
                effects
            }
            Event::DockChanged { now_ms } => {
                let mode = self.island_mode;
                let mut effects = Vec::new();
                self.transition_island(mode, true, now_ms, &mut effects);
                effects
            }
            Event::HotkeyPressed {
                trigger_mode,
                now_ms,
            } => match trigger_mode {
                TriggerMode::PushToTalk => self.start_recording(false, now_ms),
                TriggerMode::Toggle => self.toggle_recording(false, now_ms),
            },
            Event::HotkeyReleased { trigger_mode } => match trigger_mode {
                TriggerMode::PushToTalk => self.stop_recording(),
                TriggerMode::Toggle => Vec::new(),
            },
            Event::StartRecording { from_ui, now_ms } => self.start_recording(from_ui, now_ms),
            Event::ToggleRecording { from_ui, now_ms } => self.toggle_recording(from_ui, now_ms),
            Event::StopRecording => self.stop_recording(),
            Event::CancelRecording { now_ms } => {
                self.transcribe_gen = self.transcribe_gen.wrapping_add(1);
                self.hide_gen = self.hide_gen.wrapping_add(1);
                self.mic_ready = false;
                self.pending_stop = false;
                self.duration_capped = false;
                let mut effects = vec![Effect::DropStoredRecorder];
                self.set_snapshot(DictationPhase::Idle, "", None, 0, false, &mut effects);
                self.collapse_island_if_not_expanded(IslandMode::Idle, true, now_ms, &mut effects);
                effects
            }
            Event::MicReady { session } => {
                if self.transcribe_gen != session || self.phase != DictationPhase::Recording {
                    return vec![Effect::DropRecorder];
                }
                if self.pending_stop {
                    self.pending_stop = false;
                    self.mic_ready = false;
                    let capped = std::mem::take(&mut self.duration_capped);
                    self.phase = DictationPhase::Transcribing;
                    self.snapshot =
                        StateSnapshot::new(DictationPhase::Transcribing, "", None, 0, false);
                    return vec![Effect::FinishRecorder {
                        session,
                        duration_capped: capped,
                    }];
                }
                self.mic_ready = true;
                vec![Effect::StoreRecorder]
            }
            Event::MicOpenFailed {
                session,
                error,
                now_ms,
            } => {
                if self.transcribe_gen != session || self.phase != DictationPhase::Recording {
                    return Vec::new();
                }
                self.transcribe_gen = self.transcribe_gen.wrapping_add(1);
                self.mic_ready = false;
                self.pending_stop = false;
                self.duration_capped = false;
                let mut effects = Vec::new();
                self.enter_error_toast(error, 0, now_ms, &mut effects);
                effects
            }
            Event::MicStreamError {
                session,
                error,
                now_ms,
            } => {
                if self.transcribe_gen != session || self.phase != DictationPhase::Recording {
                    return Vec::new();
                }
                self.transcribe_gen = self.transcribe_gen.wrapping_add(1);
                self.mic_ready = false;
                self.pending_stop = false;
                self.duration_capped = false;
                let mut effects = vec![Effect::DropStoredRecorder];
                self.enter_error_toast(error, 0, now_ms, &mut effects);
                effects
            }
            Event::MaxDurationReached { session } => {
                if self.transcribe_gen != session || self.phase != DictationPhase::Recording {
                    return Vec::new();
                }
                self.duration_capped = true;
                self.stop_recording()
            }
            Event::TranscriptionFinished {
                session,
                text,
                duration_ms,
                pasted,
                paste_notice,
                now_ms,
            } => {
                if self.transcribe_gen != session || self.phase != DictationPhase::Transcribing {
                    return Vec::new();
                }
                let mut effects = Vec::new();
                self.enter_done_toast(text, paste_notice, duration_ms, pasted, now_ms, &mut effects);
                effects
            }
            Event::TranscriptionFailed {
                session,
                error,
                duration_ms,
                now_ms,
            } => {
                if self.transcribe_gen != session || self.phase != DictationPhase::Transcribing {
                    return Vec::new();
                }
                let mut effects = Vec::new();
                self.enter_error_toast(error, duration_ms, now_ms, &mut effects);
                effects
            }
            Event::ReturnToIdleElapsed { gen, now_ms } => {
                if self.hide_gen != gen || self.phase.is_active() {
                    return Vec::new();
                }
                let mut effects = Vec::new();
                self.set_snapshot(DictationPhase::Idle, "", None, 0, false, &mut effects);
                self.collapse_island_if_not_expanded(IslandMode::Idle, true, now_ms, &mut effects);
                effects
            }
            Event::AppExit => {
                self.transcribe_gen = self.transcribe_gen.wrapping_add(1);
                self.mic_ready = false;
                self.pending_stop = false;
                self.duration_capped = false;
                vec![Effect::DropStoredRecorder]
            }
            Event::BeginSpeakerEnrollment => {
                if self.phase.is_active() {
                    return vec![Effect::EnrollmentRejected(
                        EnrollmentBusyReason::DictationActive,
                    )];
                }
                if self.enrolling_speaker {
                    return vec![Effect::EnrollmentRejected(
                        EnrollmentBusyReason::AlreadyEnrolling,
                    )];
                }
                self.enrolling_speaker = true;
                vec![Effect::EnrollmentStarted]
            }
            Event::FinishSpeakerEnrollment => {
                self.enrolling_speaker = false;
                Vec::new()
            }
            Event::BeginRepaste { text_empty, now_ms } => {
                if text_empty {
                    return vec![Effect::RepasteSkippedEmpty];
                }
                if self.phase.is_active() {
                    return vec![Effect::RepasteRejectedBusy];
                }
                self.repaste_gen = self.repaste_gen.wrapping_add(1);
                let mut effects = Vec::new();
                self.transition_island(IslandMode::Idle, true, now_ms, &mut effects);
                effects.push(Effect::WaitRepasteFocusYield {
                    gen: self.repaste_gen,
                    delay_ms: REPASTE_FOCUS_YIELD_MS,
                });
                effects
            }
            Event::RepasteFocusYieldElapsed { gen } => {
                if self.repaste_gen != gen || self.phase.is_active() {
                    return vec![Effect::RepasteAbortedBusy];
                }
                vec![Effect::ExecuteRepaste { gen }]
            }
            Event::RepasteCompleted {
                gen,
                text,
                pasted,
                notice,
                now_ms,
            } => {
                if self.repaste_gen != gen || self.phase.is_active() {
                    return Vec::new();
                }
                let mut effects = Vec::new();
                self.enter_done_toast(text, notice, 0, pasted, now_ms, &mut effects);
                effects
            }
        }
    }

    fn toggle_recording(&mut self, from_ui: bool, now_ms: u64) -> Vec<Effect> {
        if self.phase == DictationPhase::Recording {
            self.stop_recording()
        } else if self.phase != DictationPhase::Transcribing {
            self.start_recording(from_ui, now_ms)
        } else {
            Vec::new()
        }
    }

    fn start_recording(&mut self, from_ui: bool, now_ms: u64) -> Vec<Effect> {
        if self.enrolling_speaker || self.phase.is_active() {
            return Vec::new();
        }
        self.pending_stop = false;
        self.mic_ready = false;
        self.from_ui = from_ui;
        self.duration_capped = false;
        self.hide_gen = self.hide_gen.wrapping_add(1);
        self.transcribe_gen = self.transcribe_gen.wrapping_add(1);
        self.repaste_gen = self.repaste_gen.wrapping_add(1);
        let session = self.transcribe_gen;
        let was_expanded = self.island_mode == IslandMode::Expanded;

        let mut effects = Vec::new();
        if !was_expanded {
            effects.push(Effect::CaptureForegroundContext {
                session,
                delay_ms: None,
            });
        }
        self.transition_island(IslandMode::Active, true, now_ms, &mut effects);
        if was_expanded {
            effects.push(Effect::CaptureForegroundContext {
                session,
                delay_ms: Some(EXPANDED_CONTEXT_DELAY_MS),
            });
        }
        self.set_snapshot(DictationPhase::Recording, "", None, 0, false, &mut effects);
        effects.push(Effect::StartElapsedTicker { session });
        effects.push(Effect::StartMaxDurationWatch { session });
        effects.push(Effect::OpenMicrophone { session });
        effects
    }

    fn stop_recording(&mut self) -> Vec<Effect> {
        if self.phase != DictationPhase::Recording {
            return Vec::new();
        }
        if self.mic_ready {
            self.mic_ready = false;
            self.pending_stop = false;
            let capped = std::mem::take(&mut self.duration_capped);
            self.phase = DictationPhase::Transcribing;
            self.snapshot = StateSnapshot::new(DictationPhase::Transcribing, "", None, 0, false);
            vec![Effect::TakeAndFinishRecorder {
                session: self.transcribe_gen,
                duration_capped: capped,
            }]
        } else {
            self.pending_stop = true;
            Vec::new()
        }
    }

    fn should_collapse_on_blur(&self, now_ms: u64) -> bool {
        self.island_mode == IslandMode::Expanded
            && !self.dialog_open
            && !self.enrolling_speaker
            && self
                .expanded_at_ms
                .is_some_and(|started| now_ms.saturating_sub(started) >= EXPAND_BLUR_GRACE_MS)
    }

    fn transition_island(
        &mut self,
        target: IslandMode,
        immediate_shrink: bool,
        now_ms: u64,
        effects: &mut Vec<Effect>,
    ) {
        let was_expanded = self.island_mode == IslandMode::Expanded;
        self.island_mode = target;
        self.expanded_at_ms = if target == IslandMode::Expanded {
            Some(now_ms)
        } else {
            None
        };
        self.island_gen = self.island_gen.wrapping_add(1);
        let gen = self.island_gen;
        let deferred_collapse = target != IslandMode::Expanded && was_expanded && !immediate_shrink;

        effects.push(Effect::ApplyIslandWindow {
            gen,
            target,
            was_expanded,
            focusable: target.is_focusable(),
            deferred_collapse,
        });
        effects.push(Effect::EmitIslandLayout { mode: target });
        if deferred_collapse {
            effects.push(Effect::ScheduleDeferredCollapse {
                gen,
                delay_ms: COLLAPSE_SHRINK_DELAY_MS,
            });
        }
    }

    fn collapse_island_if_not_expanded(
        &mut self,
        target: IslandMode,
        immediate: bool,
        now_ms: u64,
        effects: &mut Vec<Effect>,
    ) {
        if self.island_mode != IslandMode::Expanded {
            self.transition_island(target, immediate, now_ms, effects);
        }
    }

    fn set_snapshot(
        &mut self,
        phase: DictationPhase,
        text: impl Into<String>,
        error: Option<String>,
        elapsed_ms: u64,
        pasted: bool,
        effects: &mut Vec<Effect>,
    ) {
        self.phase = phase;
        let snap = StateSnapshot::new(phase, text, error, elapsed_ms, pasted);
        self.snapshot = snap.clone();
        effects.push(Effect::EmitState(snap));
    }

    fn enter_done_toast(
        &mut self,
        text: String,
        notice: Option<String>,
        elapsed_ms: u64,
        pasted: bool,
        now_ms: u64,
        effects: &mut Vec<Effect>,
    ) {
        self.set_snapshot(DictationPhase::Done, text, notice, elapsed_ms, pasted, effects);
        self.collapse_island_if_not_expanded(IslandMode::Toast, true, now_ms, effects);
        self.hide_gen = self.hide_gen.wrapping_add(1);
        effects.push(Effect::ScheduleReturnToIdle {
            gen: self.hide_gen,
            delay_ms: DONE_TOAST_DELAY_MS,
        });
    }

    fn enter_error_toast(
        &mut self,
        error: String,
        elapsed_ms: u64,
        now_ms: u64,
        effects: &mut Vec<Effect>,
    ) {
        self.set_snapshot(
            DictationPhase::Error,
            "",
            Some(error),
            elapsed_ms,
            false,
            effects,
        );
        self.collapse_island_if_not_expanded(IslandMode::Toast, true, now_ms, effects);
        self.hide_gen = self.hide_gen.wrapping_add(1);
        effects.push(Effect::ScheduleReturnToIdle {
            gen: self.hide_gen,
            delay_ms: ERROR_TOAST_DELAY_MS,
        });
    }
}

// ---------------------------------------------------------------------------
// Focus-return & clipboard restore planners (pure, zero-I/O)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PastePlan {
    pub should_paste: bool,
    pub simulate_keys: bool,
    pub restore_clipboard: bool,
    pub restore_delay_ms: u64,
}

pub fn plan_dictation_paste(
    auto_paste: bool,
    text: &str,
    from_ui: bool,
    restore_clipboard: bool,
    clipboard_restore_ms: u64,
) -> PastePlan {
    PastePlan {
        should_paste: auto_paste && !text.is_empty(),
        simulate_keys: !from_ui,
        restore_clipboard,
        restore_delay_ms: clipboard_restore_ms.clamp(50, 2_000),
    }
}

pub fn plan_repaste(restore_clipboard: bool, clipboard_restore_ms: u64) -> PastePlan {
    PastePlan {
        should_paste: true,
        simulate_keys: true,
        restore_clipboard,
        restore_delay_ms: clipboard_restore_ms.clamp(50, 2_000),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClipboardBackupKind {
    None,
    Text,
    Image,
}

pub fn should_restore_clipboard(
    backup: ClipboardBackupKind,
    restore_enabled: bool,
    simulated_keys: bool,
    pasted_ok: bool,
) -> bool {
    simulated_keys && pasted_ok && restore_enabled && backup != ClipboardBackupKind::None
}

// ---------------------------------------------------------------------------
// Engine lazy-wake, shared-instance ownership & hot-switch planners (pure)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AsrMode {
    Managed,
    External,
}

impl AsrMode {
    pub fn parse(value: &str) -> Self {
        if value.trim().eq_ignore_ascii_case("managed") {
            Self::Managed
        } else {
            Self::External
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineOwnership {
    Stopped,
    ManagedBySelf,
    SharedExternal,
}

impl EngineOwnership {
    pub fn classify(managed_by_self: bool, health_ok: bool) -> Self {
        if managed_by_self {
            Self::ManagedBySelf
        } else if health_ok {
            Self::SharedExternal
        } else {
            Self::Stopped
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct WakeStepInput {
    pub mode: AsrMode,
    pub health_ok: bool,
    pub managed_running: bool,
    pub session_current: bool,
    pub elapsed_ms: u64,
    pub timeout_ms: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WakeDecision {
    Ready,
    FailExternalUnreachable,
    Cancelled,
    SpawnManagedThenPoll,
    PollWait,
    FailTimeout,
}

pub fn decide_engine_wake_step(input: WakeStepInput) -> WakeDecision {
    if input.health_ok {
        return WakeDecision::Ready;
    }
    if input.mode == AsrMode::External {
        return WakeDecision::FailExternalUnreachable;
    }
    if !input.session_current {
        return WakeDecision::Cancelled;
    }
    if !input.managed_running {
        return WakeDecision::SpawnManagedThenPoll;
    }
    if input.elapsed_ms >= input.timeout_ms {
        return WakeDecision::FailTimeout;
    }
    WakeDecision::PollWait
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EngineToggleAction {
    StopManagedChild,
    ReuseSharedHealthy,
    StartManagedChild,
}

pub fn decide_engine_toggle(ownership: EngineOwnership) -> EngineToggleAction {
    match ownership {
        EngineOwnership::ManagedBySelf => EngineToggleAction::StopManagedChild,
        EngineOwnership::SharedExternal => EngineToggleAction::ReuseSharedHealthy,
        EngineOwnership::Stopped => EngineToggleAction::StartManagedChild,
    }
}

/// Only WhisperFlow-owned child processes may be terminated on app exit;
/// externally owned shared instances (e.g. started by Kora or CLI) must survive.
pub fn should_shutdown_on_exit(ownership: EngineOwnership) -> bool {
    ownership == EngineOwnership::ManagedBySelf
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchProbe {
    Unhealthy,
    Switched,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SwitchAction {
    CompleteInPlaceSwitch,
    RestartManaged { shutdown_managed_child: bool },
    FailExternalUnreachablePersistPath,
    FailUnsupported,
}

pub fn decide_model_switch(
    mode: AsrMode,
    probe: SwitchProbe,
    managed_by_self: bool,
) -> SwitchAction {
    match probe {
        SwitchProbe::Switched => SwitchAction::CompleteInPlaceSwitch,
        SwitchProbe::Unhealthy => match mode {
            AsrMode::Managed => SwitchAction::RestartManaged {
                shutdown_managed_child: managed_by_self,
            },
            AsrMode::External => SwitchAction::FailExternalUnreachablePersistPath,
        },
        SwitchProbe::Unsupported => match mode {
            AsrMode::Managed if managed_by_self => SwitchAction::RestartManaged {
                shutdown_managed_child: true,
            },
            // Never kill an externally owned shared instance or pretend restart succeeded.
            AsrMode::Managed | AsrMode::External => SwitchAction::FailUnsupported,
        },
    }
}
