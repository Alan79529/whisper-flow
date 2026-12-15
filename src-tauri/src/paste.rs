use std::thread;
use std::time::Duration;

use arboard::Clipboard;
use enigo::{
    Direction::{Click, Press, Release},
    Enigo, Key, Keyboard, Settings,
};

pub fn paste_text_at_cursor(text: &str, restore_clipboard: bool) -> Result<(), String> {
    let mut clipboard = Clipboard::new().map_err(|e| format!("clipboard: {e}"))?;
    let backup = clipboard.get_text().ok();
    clipboard
        .set_text(text.to_string())
        .map_err(|e| format!("clipboard set: {e}"))?;
    thread::sleep(Duration::from_millis(35));

    let mut enigo = Enigo::new(&Settings::default()).map_err(|e| format!("enigo: {e}"))?;
    enigo
        .key(Key::Control, Press)
        .map_err(|e| format!("ctrl press: {e}"))?;
    enigo
        .key(Key::Unicode('v'), Click)
        .map_err(|e| format!("v click: {e}"))?;
    enigo
        .key(Key::Control, Release)
        .map_err(|e| format!("ctrl release: {e}"))?;

    if restore_clipboard {
        if let Some(previous) = backup {
            thread::sleep(Duration::from_millis(180));
            clipboard
                .set_text(previous)
                .map_err(|e| format!("clipboard restore: {e}"))?;
        }
    }
    Ok(())
}

pub fn copy_text(text: &str) -> Result<(), String> {
    let mut clipboard = Clipboard::new().map_err(|e| format!("clipboard: {e}"))?;
    clipboard
        .set_text(text.to_string())
        .map_err(|e| format!("clipboard set: {e}"))
}
