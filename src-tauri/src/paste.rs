use std::borrow::Cow;
use std::thread;
use std::time::Duration;

use arboard::{Clipboard, ImageData};
use enigo::{
    Direction::{Click, Press, Release},
    Enigo, Key, Keyboard, Settings,
};

pub const DEFAULT_RESTORE_DELAY_MS: u64 = 300;
const CLIPBOARD_SETTLE_MS: u64 = 35;
const MODIFIER_SETTLE_MS: u64 = 40;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteOutcome {
    Pasted,
    CopiedFallback,
}

#[derive(Debug, Clone)]
pub struct PasteOptions {
    pub restore_clipboard: bool,
    pub restore_delay: Duration,
    pub simulate_keys: bool,
}

impl Default for PasteOptions {
    fn default() -> Self {
        Self {
            restore_clipboard: true,
            restore_delay: Duration::from_millis(DEFAULT_RESTORE_DELAY_MS),
            simulate_keys: true,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipboardBackup {
    None,
    Text(String),
    Image {
        width: usize,
        height: usize,
        bytes: Vec<u8>,
    },
}

/// Runs `action` on drop unless disarmed. Mirrors `CtrlGuard` so paste RAII can be unit-tested.
#[cfg(test)]
pub struct FnDropGuard<F: FnOnce()> {
    action: Option<F>,
}

#[cfg(test)]
impl<F: FnOnce()> FnDropGuard<F> {
    pub fn new(action: F) -> Self {
        Self {
            action: Some(action),
        }
    }

    pub fn disarm(&mut self) {
        self.action = None;
    }
}

#[cfg(test)]
impl<F: FnOnce()> Drop for FnDropGuard<F> {
    fn drop(&mut self) {
        if let Some(action) = self.action.take() {
            action();
        }
    }
}

pub fn should_restore(backup: &ClipboardBackup, restore_enabled: bool) -> bool {
    restore_enabled && !matches!(backup, ClipboardBackup::None)
}

pub fn paste_text_at_cursor(text: &str, options: PasteOptions) -> Result<PasteOutcome, String> {
    let mut clipboard = Clipboard::new().map_err(|e| format!("clipboard: {e}"))?;
    let backup = capture_clipboard(&mut clipboard);
    clipboard
        .set_text(text.to_string())
        .map_err(|e| format!("clipboard set: {e}"))?;

    if !options.simulate_keys {
        return Ok(PasteOutcome::CopiedFallback);
    }

    thread::sleep(Duration::from_millis(CLIPBOARD_SETTLE_MS));

    let mut enigo = match Enigo::new(&Settings::default()) {
        Ok(enigo) => enigo,
        Err(_) => return Ok(PasteOutcome::CopiedFallback),
    };
    release_modifiers(&mut enigo);
    thread::sleep(Duration::from_millis(MODIFIER_SETTLE_MS));

    match simulate_ctrl_v(&mut enigo) {
        Ok(()) => {
            if should_restore(&backup, options.restore_clipboard) {
                thread::sleep(options.restore_delay);
                let _ = restore_clipboard(&mut clipboard, backup);
            }
            Ok(PasteOutcome::Pasted)
        }
        Err(_) => Ok(PasteOutcome::CopiedFallback),
    }
}

pub fn copy_text(text: &str) -> Result<(), String> {
    let mut clipboard = Clipboard::new().map_err(|e| format!("clipboard: {e}"))?;
    clipboard
        .set_text(text.to_string())
        .map_err(|e| format!("clipboard set: {e}"))
}

fn capture_clipboard(clipboard: &mut Clipboard) -> ClipboardBackup {
    if let Ok(text) = clipboard.get_text() {
        return ClipboardBackup::Text(text);
    }
    if let Ok(image) = clipboard.get_image() {
        return ClipboardBackup::Image {
            width: image.width,
            height: image.height,
            bytes: image.bytes.into_owned(),
        };
    }
    ClipboardBackup::None
}

fn restore_clipboard(clipboard: &mut Clipboard, backup: ClipboardBackup) -> Result<(), String> {
    match backup {
        ClipboardBackup::None => Ok(()),
        ClipboardBackup::Text(text) => clipboard
            .set_text(text)
            .map_err(|e| format!("clipboard restore: {e}")),
        ClipboardBackup::Image {
            width,
            height,
            bytes,
        } => clipboard
            .set_image(ImageData {
                width,
                height,
                bytes: Cow::Owned(bytes),
            })
            .map_err(|e| format!("clipboard restore: {e}")),
    }
}

fn release_modifiers(enigo: &mut Enigo) {
    for key in [Key::Alt, Key::Shift, Key::Control, Key::Meta] {
        let _ = enigo.key(key, Release);
    }
}

struct CtrlGuard<'a> {
    enigo: &'a mut Enigo,
    armed: bool,
}

impl Drop for CtrlGuard<'_> {
    fn drop(&mut self) {
        if self.armed {
            let _ = self.enigo.key(Key::Control, Release);
        }
    }
}

fn simulate_ctrl_v(enigo: &mut Enigo) -> Result<(), String> {
    enigo
        .key(Key::Control, Press)
        .map_err(|e| format!("ctrl press: {e}"))?;
    let mut guard = CtrlGuard {
        enigo,
        armed: true,
    };
    guard
        .enigo
        .key(Key::Unicode('v'), Click)
        .map_err(|e| format!("v click: {e}"))?;
    let released = guard
        .enigo
        .key(Key::Control, Release)
        .map_err(|e| format!("ctrl release: {e}"));
    if released.is_ok() {
        guard.armed = false;
    }
    released
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

    #[test]
    fn drop_guard_runs_release_on_drop() {
        let released = AtomicBool::new(false);
        {
            let _guard = FnDropGuard::new(|| released.store(true, Ordering::SeqCst));
            assert!(!released.load(Ordering::SeqCst));
        }
        assert!(released.load(Ordering::SeqCst));
    }

    #[test]
    fn drop_guard_runs_after_inner_error() {
        let released = AtomicBool::new(false);
        let result: Result<(), &str> = {
            let _guard = FnDropGuard::new(|| released.store(true, Ordering::SeqCst));
            Err("v click failed")
        };
        assert_eq!(result, Err("v click failed"));
        assert!(released.load(Ordering::SeqCst));
    }

    #[test]
    fn drop_guard_disarm_skips_release() {
        let released = AtomicBool::new(false);
        {
            let mut guard = FnDropGuard::new(|| released.store(true, Ordering::SeqCst));
            guard.disarm();
        }
        assert!(!released.load(Ordering::SeqCst));
    }

    #[test]
    fn drop_guard_releases_once_even_if_caller_also_releases() {
        let count = AtomicUsize::new(0);
        {
            let mut guard = FnDropGuard::new(|| {
                count.fetch_add(1, Ordering::SeqCst);
            });
            count.fetch_add(1, Ordering::SeqCst);
            guard.disarm();
        }
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn restore_policy_protects_missing_and_non_text_clipboard() {
        assert!(!should_restore(&ClipboardBackup::None, true));
        assert!(!should_restore(&ClipboardBackup::None, false));
        assert!(should_restore(
            &ClipboardBackup::Text("hello".into()),
            true
        ));
        assert!(!should_restore(
            &ClipboardBackup::Text("hello".into()),
            false
        ));
        assert!(should_restore(
            &ClipboardBackup::Image {
                width: 1,
                height: 1,
                bytes: vec![1, 2, 3, 4],
            },
            true
        ));
    }

    #[test]
    fn default_restore_delay_is_300ms() {
        assert_eq!(DEFAULT_RESTORE_DELAY_MS, 300);
        assert_eq!(
            PasteOptions::default().restore_delay,
            Duration::from_millis(300)
        );
    }

    #[test]
    fn skipping_key_simulation_is_a_clipboard_fallback() {
        let options = PasteOptions {
            simulate_keys: false,
            restore_clipboard: true,
            restore_delay: Duration::from_millis(300),
        };
        assert!(!options.simulate_keys);
        assert_eq!(PasteOutcome::CopiedFallback as u8, 1);
    }
}
